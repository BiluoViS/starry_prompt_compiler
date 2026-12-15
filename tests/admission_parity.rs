use std::collections::BTreeMap;

use serde_json::Value;
use starry_prompt_compiler::admission::{
    AdmissionBudget, AdmissionMode, PreparedCandidates, PreparedEmission, PreparedUnit, Retention,
    UnitIdentity, WorldInfoPolicy, admit_candidates,
};

const FIXTURE: &str =
    include_str!("fixtures/admission_parity/required_projection_admission_v1.json");

fn fixture_value() -> Value {
    serde_json::from_str(FIXTURE).expect("parity fixture must be valid JSON")
}

fn candidates_from_fixture(value: &Value) -> PreparedCandidates {
    let candidates = &value["candidates"];
    let units = candidates["units"]
        .as_array()
        .expect("fixture candidates.units must be an array")
        .iter()
        .map(|unit| {
            let projections = unit["unit_projections"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|projection| {
                    serde_json::from_value::<UnitIdentity>(projection)
                        .expect("fixture projection must match Rust wire shape")
                })
                .collect();
            PreparedUnit {
                unit_id: unit["unit_id"].as_str().unwrap().to_owned(),
                source_resource_id: unit["source_resource_id"].as_str().unwrap().to_owned(),
                retention: serde_json::from_value(unit["retention"].clone()).unwrap(),
                budget_tier: serde_json::from_value(unit["budget_tier"].clone()).unwrap(),
                worldbook_id: unit["worldbook_id"].as_str().map(str::to_owned),
                ignore_worldbook_budget: unit["ignore_worldbook_budget"].as_bool().unwrap(),
                budget_priority: unit["budget_priority"].as_i64().unwrap_or_default() as i32,
                unit_projections: projections,
            }
        })
        .collect();
    let emissions = candidates["emissions"]
        .as_array()
        .expect("fixture candidates.emissions must be an array")
        .iter()
        .map(|emission| PreparedEmission {
            emission_id: emission["emission_id"].as_str().unwrap().to_owned(),
            unit_id: emission["unit_id"].as_str().unwrap().to_owned(),
        })
        .collect();

    PreparedCandidates {
        digest: value["admission"]["candidate_digest"]
            .as_str()
            .unwrap()
            .to_owned(),
        units,
        emissions,
        trace: Vec::new(),
    }
}

fn budget_from_fixture(value: &Value) -> AdmissionBudget {
    serde_json::from_value(value["admission"].clone())
        .expect("fixture admission must match Rust budget wire shape")
}

#[test]
fn replays_dart_required_projection_admission() {
    let value = fixture_value();
    let candidates = candidates_from_fixture(&value);
    let budget = budget_from_fixture(&value);
    let result = admit_candidates(
        &candidates,
        &budget,
        &WorldInfoPolicy::default(),
        &BTreeMap::new(),
        AdmissionMode::RequiredContext,
    )
    .expect("the Dart fixture must remain admissible in Rust");

    let expected_units: Vec<String> = value["plan"]["selected_units"]
        .as_array()
        .unwrap()
        .iter()
        .map(|unit| unit["unit_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(result.selected_unit_ids, expected_units);

    let expected_emissions: Vec<Value> = value["plan"]["emissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|emission| {
            serde_json::json!({
                "emission_id": emission["emission_id"],
                "unit_id": emission["unit_id"]
            })
        })
        .collect();
    let actual_emissions: Vec<Value> = result
        .emissions
        .iter()
        .map(|emission| serde_json::to_value(emission).unwrap())
        .collect();
    assert_eq!(actual_emissions, expected_emissions);

    let expected_trace = value["plan"]["admission_trace"].clone();
    assert_eq!(serde_json::to_value(result.trace).unwrap(), expected_trace);
}

#[test]
fn preserves_stable_admission_error_codes() {
    let empty = PreparedCandidates {
        digest: "candidate".to_owned(),
        units: Vec::new(),
        emissions: Vec::new(),
        trace: Vec::new(),
    };
    let mut stale = AdmissionBudget {
        candidate_digest: "stale".to_owned(),
        budget_snapshot_digest: "budget".to_owned(),
        layout_history_digest: "layout".to_owned(),
        input_limit: 100,
        worldbook_available_tokens: 100,
        emission_costs: BTreeMap::new(),
        admitted_non_worldbook_unit_ids: Vec::new(),
        fixed_context_cost: 0,
        non_worldbook_prompt_cost: 0,
        protected_history_cost: 0,
        requires_compaction: false,
        trace: Vec::new(),
    };
    assert_eq!(
        admit_candidates(
            &empty,
            &stale,
            &WorldInfoPolicy::default(),
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap_err()
        .code,
        "prompt_plan.context_snapshot_stale"
    );

    let candidate_with_emission = PreparedCandidates {
        digest: "candidate".to_owned(),
        units: Vec::new(),
        emissions: vec![PreparedEmission {
            emission_id: "e:one".to_owned(),
            unit_id: "one".to_owned(),
        }],
        trace: Vec::new(),
    };
    stale.candidate_digest = "candidate".to_owned();
    assert_eq!(
        admit_candidates(
            &candidate_with_emission,
            &stale,
            &WorldInfoPolicy::default(),
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap_err()
        .code,
        "prompt_plan.incomplete_cost_vector"
    );

    let required = PreparedCandidates {
        digest: "required".to_owned(),
        units: vec![PreparedUnit {
            unit_id: "required".to_owned(),
            source_resource_id: "card".to_owned(),
            retention: Retention::Required,
            budget_tier: serde_json::from_str("\"mandatory\"").unwrap(),
            worldbook_id: None,
            ignore_worldbook_budget: false,
            budget_priority: 0,
            unit_projections: Vec::new(),
        }],
        emissions: Vec::new(),
        trace: Vec::new(),
    };
    stale.candidate_digest = "required".to_owned();
    assert_eq!(
        admit_candidates(
            &required,
            &stale,
            &WorldInfoPolicy::default(),
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap_err()
        .code,
        "prompt_plan.required_unit_rejected"
    );
}
