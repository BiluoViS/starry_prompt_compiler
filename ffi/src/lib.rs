//! Stable C ABI over the pure Rust prompt compiler.
//!
//! All requests and responses are UTF-8 JSON envelopes. The Dart injection
//! service owns HTTP, asset codecs and response shaping; this crate only exposes
//! compile, prepare, match and admit.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde::{Deserialize, Serialize};
use serde_json::json;
use starry_prompt_compiler::admission::{
    AdmissionBudget, AdmissionMode, AdmissionTrace, BudgetTier, PreparedCandidates,
    PreparedEmission, PreparedUnit, Retention, UnitIdentity, WorldInfoPolicy, admit_candidates,
    digest_json,
};
use starry_prompt_compiler::knowledge::KnowledgeInput;
use starry_prompt_compiler::regex::{Rule, Substitution, preview};
use starry_prompt_compiler::template::{TemplateContext, TemplateEnvironment, TemplateState};
use starry_prompt_compiler::{BUILD_ID, CompileInput, Frozen, compile};

const FFI_ABI_VERSION: &str = "1";
const FFI_SCHEMA_DIGEST: &str = "starry-prompt-compiler-ffi-v1";

#[derive(Debug, Deserialize)]
struct AdmitRequest {
    candidates: PreparedCandidates,
    budget: AdmissionBudget,
    #[serde(default)]
    policy: WorldInfoPolicy,
    #[serde(default)]
    worldbook_token_budgets: BTreeMap<String, u64>,
    #[serde(default)]
    mode: AdmissionMode,
}

#[derive(Debug, Deserialize)]
struct MatchRequest {
    input: KnowledgeInput,
    environment: TemplateEnvironment,
}

#[derive(Debug, Deserialize)]
struct AdmitFlatRequest {
    units: Vec<FlatUnit>,
    available_tokens: Option<u64>,
    input_limit: Option<u64>,
    worldbook_available_tokens: Option<u64>,
    #[serde(default)]
    policy: WorldInfoPolicy,
    #[serde(default)]
    worldbook_token_budgets: BTreeMap<String, u64>,
    #[serde(default)]
    mode: AdmissionMode,
}

#[derive(Debug, Deserialize)]
struct ResolveRequest {
    input: KnowledgeInput,
    environment: TemplateEnvironment,
    units: Vec<FlatUnit>,
    available_tokens: Option<u64>,
    input_limit: Option<u64>,
    worldbook_available_tokens: Option<u64>,
    #[serde(default)]
    policy: WorldInfoPolicy,
    #[serde(default)]
    worldbook_token_budgets: BTreeMap<String, u64>,
    #[serde(default)]
    mode: AdmissionMode,
}

#[derive(Debug, Deserialize)]
struct ExpandMacrosRequest {
    texts: Vec<String>,
    #[serde(default)]
    environment: TemplateEnvironment,
    #[serde(default)]
    context: TemplateContext,
}

#[derive(Debug, Serialize)]
struct ExpandMacrosResult {
    texts: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ApplyRegexRequest {
    texts: Vec<String>,
    pattern: String,
    replacement: String,
}

#[derive(Debug, Serialize)]
struct ApplyRegexResult {
    texts: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct FlatUnit {
    unit_id: String,
    source_resource_id: String,
    retention: Retention,
    budget_tier: BudgetTier,
    worldbook_id: Option<String>,
    #[serde(default)]
    ignore_worldbook_budget: bool,
    #[serde(default)]
    budget_priority: i32,
    #[serde(default)]
    unit_projections: Vec<UnitIdentity>,
    cost: u64,
}

#[derive(Debug, Serialize)]
struct AdmitFlatResult {
    selected_unit_ids: Vec<String>,
    trace: Vec<AdmissionTrace>,
    requires_compaction: bool,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: String,
    message: String,
}

#[derive(Debug, Serialize)]
struct Metadata {
    core_build_id: &'static str,
    ffi_abi_version: &'static str,
    schema_digest: &'static str,
}

fn ok_envelope<T: Serialize>(value: &T) -> String {
    serde_json::to_string(&json!({"ok": true, "result": value}))
        .unwrap_or_else(|error| error_envelope("serialize_failed", error.to_string()))
}

fn error_envelope(code: &str, message: impl Into<String>) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "error": ErrorBody {
            code: code.to_string(),
            message: message.into(),
        },
    }))
    .unwrap_or_else(|_| {
        "{\"ok\":false,\"error\":{\"code\":\"serialize_failed\",\"message\":\"error\"}}".to_string()
    })
}

fn handle_compile(request: &str) -> String {
    let input: CompileInput = match serde_json::from_str(request) {
        Ok(input) => input,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    match compile(&input) {
        Ok(frozen) => ok_envelope(&frozen),
        Err(error) => error_envelope("compile_failed", error.to_string()),
    }
}

fn handle_prepare(request: &str) -> String {
    let frozen: Frozen = match serde_json::from_str(request) {
        Ok(frozen) => frozen,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    ok_envelope(&PreparedCandidates::from_frozen(&frozen))
}

fn handle_admit(request: &str) -> String {
    let request: AdmitRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    match admit_candidates(
        &request.candidates,
        &request.budget,
        &request.policy,
        &request.worldbook_token_budgets,
        request.mode,
    ) {
        Ok(result) => ok_envelope(&result),
        Err(error) => error_envelope(error.code, error.message),
    }
}

fn handle_match(request: &str) -> String {
    let request: MatchRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    match starry_prompt_compiler::match_knowledge(&request.input, &request.environment) {
        Ok(matches) => ok_envelope(&matches),
        Err(error) => error_envelope("match_failed", error.to_string()),
    }
}

fn handle_resolve(request: &str) -> String {
    let request: ResolveRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    let matches =
        match starry_prompt_compiler::match_knowledge(&request.input, &request.environment) {
            Ok(matches) => matches,
            Err(error) => return error_envelope("match_failed", error.to_string()),
        };
    let matched: BTreeSet<&str> = matches
        .iter()
        .map(|matched| matched.entry_id.as_str())
        .collect();
    let units = request
        .units
        .into_iter()
        .filter(|unit| matched.contains(unit.unit_id.as_str()))
        .collect();
    let admission = admit_flat_envelope(&AdmitFlatRequest {
        units,
        available_tokens: request.available_tokens,
        input_limit: request.input_limit,
        worldbook_available_tokens: request.worldbook_available_tokens,
        policy: request.policy,
        worldbook_token_budgets: request.worldbook_token_budgets,
        mode: request.mode,
    });
    let envelope: serde_json::Value = match serde_json::from_str(&admission) {
        Ok(envelope) => envelope,
        Err(error) => return error_envelope("serialize_failed", error.to_string()),
    };
    if envelope.get("ok") != Some(&serde_json::Value::Bool(true)) {
        return admission;
    }
    ok_envelope(&json!({
        "matches": matches,
        "admission": envelope.get("result"),
        "compiler_build_id": BUILD_ID,
    }))
}

fn handle_fixed_edition(request: &str) -> String {
    let Ok(input) = serde_json::from_str(request) else {
        return error_envelope("invalid_input", "invalid fixed edition request");
    };
    match starry_prompt_compiler::template::fixed::compile(input) {
        Ok(result) => ok_envelope(&result),
        Err(_) => error_envelope("invalid_input", "fixed edition compilation failed"),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_compile_fixed_edition(
    request_json: *const c_char,
) -> *mut c_char {
    run_ffi(request_json, handle_fixed_edition)
}

fn handle_expand_macros(request: &str) -> String {
    let request: ExpandMacrosRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    let mut state = match TemplateState::new(&request.environment) {
        Ok(state) => state,
        Err(error) => return error_envelope("template_failed", error.to_string()),
    };
    let mut texts = Vec::with_capacity(request.texts.len());
    for text in &request.texts {
        match state.expand(text, &request.context) {
            Ok(expanded) => texts.push(expanded),
            Err(error) => return error_envelope("template_failed", error.to_string()),
        }
    }
    ok_envelope(&ExpandMacrosResult { texts })
}

fn handle_apply_regex(request: &str) -> String {
    let request: ApplyRegexRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    let rule = Rule {
        id: "dsh".to_string(),
        pattern: request.pattern,
        replacement: request.replacement,
        trim_strings: Vec::new(),
        placements: BTreeSet::new(),
        order: 0,
        disabled: false,
        display_only: false,
        prompt_only: false,
        run_on_edit: false,
        substitution: Substitution::None,
        min_depth: None,
        max_depth: None,
    };
    let mut texts = Vec::with_capacity(request.texts.len());
    for text in &request.texts {
        match preview(&rule, text, None, None) {
            Ok(preview) => texts.push(preview.text),
            Err(error) => return error_envelope("regex_failed", error.to_string()),
        }
    }
    ok_envelope(&ApplyRegexResult { texts })
}

fn handle_admit_flat(request: &str) -> String {
    let request: AdmitFlatRequest = match serde_json::from_str(request) {
        Ok(request) => request,
        Err(error) => return error_envelope("invalid_input", error.to_string()),
    };
    admit_flat_envelope(&request)
}

fn admit_flat_envelope(request: &AdmitFlatRequest) -> String {
    let units: Vec<PreparedUnit> = request
        .units
        .iter()
        .map(|unit| PreparedUnit {
            unit_id: unit.unit_id.clone(),
            source_resource_id: unit.source_resource_id.clone(),
            retention: unit.retention,
            budget_tier: unit.budget_tier,
            worldbook_id: unit.worldbook_id.clone(),
            ignore_worldbook_budget: unit.ignore_worldbook_budget,
            budget_priority: unit.budget_priority,
            unit_projections: unit.unit_projections.clone(),
        })
        .collect();
    let emissions: Vec<PreparedEmission> = units
        .iter()
        .map(|unit| PreparedEmission {
            emission_id: format!("e:{}", unit.unit_id),
            unit_id: unit.unit_id.clone(),
        })
        .collect();
    let emission_costs: BTreeMap<String, u64> = emissions
        .iter()
        .zip(request.units.iter())
        .map(|(emission, unit)| (emission.emission_id.clone(), unit.cost))
        .collect();
    let mut candidates = PreparedCandidates {
        digest: String::new(),
        units,
        emissions,
        trace: Vec::new(),
    };
    candidates.digest = digest_json(&candidates);

    let available = request
        .available_tokens
        .or(request.input_limit)
        .unwrap_or(1 << 30);
    let input_limit = request.input_limit.unwrap_or(available).max(1);
    let worldbook_available_tokens = request.worldbook_available_tokens.unwrap_or(available);
    let budget = AdmissionBudget {
        candidate_digest: candidates.digest.clone(),
        budget_snapshot_digest: digest_json(&serde_json::json!({
            "available_tokens": request.available_tokens,
            "input_limit": input_limit,
        })),
        layout_history_digest: digest_json(&Vec::<String>::new()),
        input_limit,
        worldbook_available_tokens,
        emission_costs,
        admitted_non_worldbook_unit_ids: Vec::new(),
        fixed_context_cost: 0,
        non_worldbook_prompt_cost: 0,
        protected_history_cost: 0,
        requires_compaction: false,
        trace: Vec::new(),
    };

    match admit_candidates(
        &candidates,
        &budget,
        &request.policy,
        &request.worldbook_token_budgets,
        request.mode,
    ) {
        Ok(result) => ok_envelope(&AdmitFlatResult {
            selected_unit_ids: result.selected_unit_ids,
            trace: result.trace,
            requires_compaction: result.requires_compaction,
        }),
        Err(error) => error_envelope(error.code, error.message),
    }
}

fn run_ffi(request: *const c_char, handler: fn(&str) -> String) -> *mut c_char {
    let response = catch_unwind(AssertUnwindSafe(|| {
        if request.is_null() {
            return error_envelope("invalid_input", "request pointer is null");
        }
        let request = unsafe { CStr::from_ptr(request) };
        match request.to_str() {
            Ok(request) => handler(request),
            Err(error) => error_envelope("invalid_input", error.to_string()),
        }
    }))
    .unwrap_or_else(|_| error_envelope("panic", "compiler panicked"));
    to_c_string(response)
}

fn to_c_string(value: String) -> *mut c_char {
    let value = value.replace('\0', "\\u0000");
    CString::new(value)
        .unwrap_or_else(|_| CString::new(error_envelope("serialize_failed", "NUL byte")).unwrap())
        .into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_compile(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_compile)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_prepare(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_prepare)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_admit(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_admit)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_resolve(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_resolve)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_expand_macros(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_expand_macros)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_apply_regex(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_apply_regex)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_match(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_match)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_admit_flat(request_json: *const c_char) -> *mut c_char {
    run_ffi(request_json, handle_admit_flat)
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_build_id() -> *mut c_char {
    to_c_string(BUILD_ID.to_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn starry_prompt_compiler_metadata() -> *mut c_char {
    to_c_string(
        serde_json::to_string(&Metadata {
            core_build_id: BUILD_ID,
            ffi_abi_version: FFI_ABI_VERSION,
            schema_digest: FFI_SCHEMA_DIGEST,
        })
        .unwrap_or_else(|error| error_envelope("serialize_failed", error.to_string())),
    )
}

/// # Safety
/// `pointer` must be a value returned by one of the functions in this crate,
/// or null. It must not be freed twice.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn starry_prompt_compiler_free(pointer: *mut c_char) {
    if !pointer.is_null() {
        unsafe {
            drop(CString::from_raw(pointer));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn minimal_compile_request() -> String {
        json!({
            "binding": {
                "operation_id": "op-1",
                "topic_id": "topic-1",
                "branch_revision": 1,
                "history_watermark": 0
            },
            "current_input": "hello",
            "speaker": {"name": "assistant"},
            "environment": {},
            "history": []
        })
        .to_string()
    }

    #[test]
    fn compile_and_prepare_round_trip() {
        let compiled = handle_compile(&minimal_compile_request());
        let compiled: Value = serde_json::from_str(&compiled).unwrap();
        assert_eq!(compiled["ok"], true);
        let frozen = compiled["result"].clone().to_string();
        let prepared = handle_prepare(&frozen);
        let prepared: Value = serde_json::from_str(&prepared).unwrap();
        assert_eq!(prepared["ok"], true);
        assert!(prepared["result"]["digest"].as_str().is_some());
    }

    #[test]
    fn admit_empty_candidate_set() {
        let compiled = handle_compile(&minimal_compile_request());
        let compiled: Value = serde_json::from_str(&compiled).unwrap();
        let frozen: Frozen = serde_json::from_value(compiled["result"].clone()).unwrap();
        let candidates = PreparedCandidates::from_frozen(&frozen);
        let budget = AdmissionBudget {
            candidate_digest: candidates.digest.clone(),
            budget_snapshot_digest: "budget".to_string(),
            layout_history_digest: "layout".to_string(),
            input_limit: 100,
            worldbook_available_tokens: 100,
            emission_costs: candidates
                .emissions
                .iter()
                .map(|emission| (emission.emission_id.clone(), 1))
                .collect(),
            admitted_non_worldbook_unit_ids: Vec::new(),
            fixed_context_cost: 0,
            non_worldbook_prompt_cost: 0,
            protected_history_cost: 0,
            requires_compaction: false,
            trace: Vec::new(),
        };
        let request = json!({
            "candidates": candidates,
            "budget": budget,
            "policy": {"enabled": false},
            "worldbook_token_budgets": {},
            "mode": "required_context"
        })
        .to_string();
        let response = handle_admit(&request);
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["selected_unit_ids"], json!([]));
    }

    #[test]
    fn invalid_json_returns_structured_error() {
        let response = handle_compile("not json");
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "invalid_input");
    }

    #[test]
    fn build_id_is_available() {
        assert_eq!(BUILD_ID.len(), 16);
    }

    #[test]
    fn metadata_pins_core_and_abi_contract() {
        let pointer = starry_prompt_compiler_metadata();
        let text = unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned();
        unsafe { starry_prompt_compiler_free(pointer) };
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["core_build_id"], BUILD_ID);
        assert_eq!(value["ffi_abi_version"], FFI_ABI_VERSION);
        assert_eq!(value["schema_digest"], FFI_SCHEMA_DIGEST);
    }

    #[test]
    fn expand_macros_uses_template_time_and_seeded_random() {
        let response = handle_expand_macros(
            &json!({
                "texts": ["{{time}}/{{random::1::3}}"],
                "environment": {
                    "time": {
                        "time": "12:34",
                        "time_12h": "12:34 PM",
                        "date": "2026-12-13",
                        "date_local": "12/13/2026",
                        "weekday": "Sunday",
                        "day": "13",
                        "month": "December",
                        "year": "2026",
                        "datetime": "2026-12-13 12:34:00",
                        "iso_date": "2026-12-13T12:34:00"
                    },
                    "random_seed": 7
                },
                "context": {}
            })
            .to_string(),
        );
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["texts"][0], "12:34/1");
    }

    #[test]
    fn apply_regex_uses_capture_groups() {
        let response = handle_apply_regex(
            &json!({
                "texts": ["abc123"],
                "pattern": "/([a-z]+)(\\d+)/",
                "replacement": "$2-$1"
            })
            .to_string(),
        );
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["ok"], true);
        assert_eq!(response["result"]["texts"][0], "123-abc");
    }

    fn text(pointer: *mut c_char) -> String {
        assert!(!pointer.is_null());
        let value = unsafe { CStr::from_ptr(pointer) }
            .to_str()
            .unwrap()
            .to_owned();
        unsafe { starry_prompt_compiler_free(pointer) };
        value
    }

    fn envelope(pointer: *mut c_char) -> Value {
        serde_json::from_str(&text(pointer)).unwrap()
    }

    #[test]
    fn null_pointer_returns_structured_error() {
        let value = envelope(starry_prompt_compiler_compile(std::ptr::null()));
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], "invalid_input");
    }

    #[test]
    fn invalid_utf8_returns_structured_error() {
        let bytes = [0xffu8, 0xfe, 0xfd, 0x00];
        let value = envelope(starry_prompt_compiler_compile(bytes.as_ptr().cast()));
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], "invalid_input");
    }

    #[test]
    fn panic_is_caught_as_stable_envelope() {
        fn panic_handler(_: &str) -> String {
            panic!("test panic")
        }
        let request = CString::new("{}").unwrap();
        let pointer = run_ffi(request.as_ptr(), panic_handler);
        let value = envelope(pointer);
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], "panic");
    }

    #[test]
    fn free_accepts_null_and_repeated_calls_stay_well_formed() {
        unsafe { starry_prompt_compiler_free(std::ptr::null_mut()) };
        for _ in 0..64 {
            let built = text(starry_prompt_compiler_build_id());
            assert_eq!(built.len(), 16);
            let meta = envelope(starry_prompt_compiler_metadata());
            assert_eq!(meta["ffi_abi_version"], FFI_ABI_VERSION);
            let invalid = envelope(starry_prompt_compiler_compile(
                CString::new("not json").unwrap().as_ptr(),
            ));
            assert_eq!(invalid["error"]["code"], "invalid_input");
        }
    }
}
