//! Deterministic world-info admission over an already-prepared candidate set.
//!
//! This module ports the Dart `WorldInfoBudgetAdmissionService` contract without
//! depending on host I/O. The caller remains responsible for matching, macro
//! expansion and model capacity; this module only selects and charges frozen
//! units against an explicit budget.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::plan::{Emission, Equivalence, Frozen, SourceKind, Tier};

/// Whether a unit must survive admission or may be dropped for budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    Required,
    Optional,
}

/// Priority tier used before `budget_priority`. Order is significant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetTier {
    Mandatory,
    High,
    Normal,
    Low,
}

/// External injection allowances admit only worldbook units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionMode {
    #[default]
    RequiredContext,
    InjectionAllowance,
}

/// Exact projected content identity used to avoid injecting the same text twice.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UnitIdentity {
    pub asset_id: String,
    pub revision: String,
    pub unit_id: String,
    pub scope: String,
}

/// A frozen unit as seen by admission. `expanded_text` is intentionally absent:
/// costs arrive through the host-provided cost vector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedUnit {
    pub unit_id: String,
    pub source_resource_id: String,
    pub retention: Retention,
    pub budget_tier: BudgetTier,
    pub worldbook_id: Option<String>,
    pub ignore_worldbook_budget: bool,
    pub budget_priority: i32,
    pub unit_projections: Vec<UnitIdentity>,
}

/// One emitted placement for a unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedEmission {
    pub emission_id: String,
    pub unit_id: String,
}

/// Trace entry produced by admission or deduplication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmissionTrace {
    pub unit_id: String,
    pub stage: String,
    pub reason: String,
    pub source_resource_id: Option<String>,
}

/// Candidate envelope used by admission. Later FFI layers add source snapshots
/// and input digests; this module needs only identity, units and emissions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedCandidates {
    pub digest: String,
    pub units: Vec<PreparedUnit>,
    pub emissions: Vec<PreparedEmission>,
    pub trace: Vec<AdmissionTrace>,
}

impl PreparedCandidates {
    /// Adapt a compiler `Frozen` result into the admission envelope.
    ///
    /// Knowledge units carry their book through `budget_group`; projections are
    /// encoded by the compiler as `lore:[scope, unit_id]` equivalence keys.
    pub fn from_frozen(frozen: &Frozen) -> Self {
        let units = frozen
            .units
            .iter()
            .map(|unit| {
                let worldbook_id = (unit.source_kind == SourceKind::Knowledge)
                    .then(|| unit.budget_group.as_ref().map(|group| group.id.clone()))
                    .flatten();
                let ignore_worldbook_budget =
                    unit.budget_group.as_ref().is_some_and(|group| group.exempt);
                let retention = if unit.tier == Tier::Required {
                    Retention::Required
                } else {
                    Retention::Optional
                };
                let budget_tier = match unit.tier {
                    Tier::Required => BudgetTier::Mandatory,
                    Tier::High => BudgetTier::High,
                    Tier::Normal => BudgetTier::Normal,
                    Tier::Low => BudgetTier::Low,
                };
                PreparedUnit {
                    unit_id: unit.id.clone(),
                    source_resource_id: unit.source.resource_id.clone(),
                    retention,
                    budget_tier,
                    worldbook_id,
                    ignore_worldbook_budget,
                    budget_priority: unit.priority,
                    unit_projections: unit
                        .equivalent_to
                        .iter()
                        .filter_map(projection_from_equivalence)
                        .collect(),
                }
            })
            .collect();
        let emissions = frozen
            .emissions
            .iter()
            .map(|emission| PreparedEmission {
                emission_id: emission_id(emission),
                unit_id: emission.unit_id.clone(),
            })
            .collect();
        Self {
            digest: digest_json(frozen),
            units,
            emissions,
            trace: Vec::new(),
        }
    }
}

fn projection_from_equivalence(equivalence: &Equivalence) -> Option<UnitIdentity> {
    let raw = equivalence.key.strip_prefix("lore:")?;
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let values = value.as_array()?;
    let scope = values.first()?.as_str()?;
    let unit_id = values.get(1)?.as_str()?;
    Some(UnitIdentity {
        asset_id: equivalence.source.resource_id.clone(),
        revision: equivalence.source.revision.clone(),
        unit_id: unit_id.to_string(),
        scope: scope.to_string(),
    })
}

fn emission_id(emission: &Emission) -> String {
    format!("{}#{}", emission.unit_id, emission.sequence)
}

/// FNV-1a over a deterministic JSON encoding. This is an internal identity for
/// the FFI envelope, not an authorization signature.
pub fn digest_json<T: Serialize>(value: &T) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    if let Ok(bytes) = serde_json::to_vec(value) {
        for byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("{hash:016x}")
}

/// Host-resolved costs and limits. The compiler never derives a model window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdmissionBudget {
    pub candidate_digest: String,
    pub budget_snapshot_digest: String,
    pub layout_history_digest: String,
    pub input_limit: u64,
    pub worldbook_available_tokens: u64,
    pub emission_costs: BTreeMap<String, u64>,
    pub admitted_non_worldbook_unit_ids: Vec<String>,
    pub fixed_context_cost: u64,
    pub non_worldbook_prompt_cost: u64,
    pub protected_history_cost: u64,
    pub requires_compaction: bool,
    pub trace: Vec<AdmissionTrace>,
}

/// Worldbook sub-budget policy. `percent` is applied to the host input limit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldInfoPolicy {
    pub enabled: bool,
    pub percent: f64,
    pub cap_tokens: Option<u64>,
    pub min_tokens: u64,
}

impl Default for WorldInfoPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            percent: 0.25,
            cap_tokens: None,
            min_tokens: 0,
        }
    }
}

impl WorldInfoPolicy {
    pub fn resolve_budget_tokens(&self, available_input_tokens: Option<u64>) -> Option<u64> {
        if !self.enabled {
            return None;
        }
        let available = available_input_tokens?;
        let raw = (available as f64 * self.percent).floor() as u64;
        let min_applied = raw.max(self.min_tokens);
        Some(match self.cap_tokens {
            Some(cap) => min_applied.min(cap),
            None => min_applied,
        })
    }
}

/// Result of admission. `unit_costs` is the validated cost vector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdmissionResult {
    pub candidate_digest: String,
    pub budget_snapshot_digest: String,
    pub selected_unit_ids: Vec<String>,
    pub emissions: Vec<PreparedEmission>,
    pub unit_costs: BTreeMap<String, u64>,
    pub trace: Vec<AdmissionTrace>,
    pub requires_compaction: bool,
}

/// Stable error code plus a human-readable detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionError {
    pub code: &'static str,
    pub message: String,
}

impl AdmissionError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for AdmissionError {
    fn fmt(&self, writer: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(writer, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AdmissionError {}

impl AdmissionBudget {
    /// Validate the host budget against the candidate set and return per-unit
    /// costs. Mirrors `PromptAdmissionBudget.validateFor` in the Dart contract.
    pub fn validate_for(
        &self,
        candidates: &PreparedCandidates,
    ) -> Result<BTreeMap<String, u64>, AdmissionError> {
        if self.candidate_digest != candidates.digest {
            return Err(AdmissionError::new(
                "prompt_plan.context_snapshot_stale",
                "candidate digest does not match the supplied budget",
            ));
        }

        let emission_ids: BTreeSet<&str> = candidates
            .emissions
            .iter()
            .map(|emission| emission.emission_id.as_str())
            .collect();
        if self.emission_costs.len() != emission_ids.len()
            || !self
                .emission_costs
                .keys()
                .all(|key| emission_ids.contains(key.as_str()))
        {
            return Err(AdmissionError::new(
                "prompt_plan.incomplete_cost_vector",
                "cost vector does not cover exactly the candidate emissions",
            ));
        }

        let by_id: BTreeMap<&str, &PreparedUnit> = candidates
            .units
            .iter()
            .map(|unit| (unit.unit_id.as_str(), unit))
            .collect();
        for unit_id in &self.admitted_non_worldbook_unit_ids {
            match by_id.get(unit_id.as_str()) {
                Some(unit) if unit.worldbook_id.is_none() => {}
                _ => {
                    return Err(AdmissionError::new(
                        "prompt_plan.invalid_host_admission",
                        format!("host admitted an unknown or worldbook unit: {unit_id}"),
                    ));
                }
            }
        }

        let admitted: BTreeSet<&str> = self
            .admitted_non_worldbook_unit_ids
            .iter()
            .map(String::as_str)
            .collect();
        for unit in &candidates.units {
            if unit.worldbook_id.is_none()
                && unit.retention == Retention::Required
                && !admitted.contains(unit.unit_id.as_str())
            {
                return Err(AdmissionError::new(
                    "prompt_plan.required_unit_rejected",
                    format!("required unit was not admitted: {}", unit.unit_id),
                ));
            }
        }

        let mut unit_costs: BTreeMap<String, u64> = BTreeMap::new();
        for emission in &candidates.emissions {
            let cost = *self
                .emission_costs
                .get(&emission.emission_id)
                .ok_or_else(|| {
                    AdmissionError::new(
                        "prompt_plan.incomplete_cost_vector",
                        format!("missing cost for emission: {}", emission.emission_id),
                    )
                })?;
            *unit_costs.entry(emission.unit_id.clone()).or_insert(0) += cost;
        }

        let actual_cost =
            self.admitted_non_worldbook_unit_ids
                .iter()
                .try_fold(0u64, |sum, unit_id| {
                    unit_costs
                        .get(unit_id)
                        .map(|cost| sum + cost)
                        .ok_or_else(|| {
                            AdmissionError::new(
                                "prompt_plan.invalid_host_admission",
                                format!("admitted unit has no emission cost: {unit_id}"),
                            )
                        })
                })?;
        if actual_cost != self.non_worldbook_prompt_cost {
            return Err(AdmissionError::new(
                "prompt_plan.non_worldbook_cost_mismatch",
                format!(
                    "admitted non-worldbook cost {actual_cost} does not match {}",
                    self.non_worldbook_prompt_cost
                ),
            ));
        }

        Ok(unit_costs)
    }

    fn validate_shape(&self) -> Result<(), AdmissionError> {
        if self.input_limit == 0
            || self.worldbook_available_tokens > self.input_limit
            || self
                .fixed_context_cost
                .checked_add(self.non_worldbook_prompt_cost)
                .and_then(|sum| sum.checked_add(self.protected_history_cost))
                .and_then(|sum| sum.checked_add(self.worldbook_available_tokens))
                .is_none_or(|sum| sum > self.input_limit)
        {
            return Err(AdmissionError::new(
                "prompt_plan.invalid_admission_budget",
                "admission budget exceeds the input limit",
            ));
        }

        let unique: BTreeSet<&str> = self
            .admitted_non_worldbook_unit_ids
            .iter()
            .map(String::as_str)
            .collect();
        if unique.len() != self.admitted_non_worldbook_unit_ids.len() {
            return Err(AdmissionError::new(
                "prompt_plan.invalid_admission_budget",
                "host admission contains duplicate unit ids",
            ));
        }
        Ok(())
    }
}

/// Select worldbook units and return the retained subset in candidate order.
pub fn admit_candidates(
    candidates: &PreparedCandidates,
    budget: &AdmissionBudget,
    policy: &WorldInfoPolicy,
    worldbook_token_budgets: &BTreeMap<String, u64>,
    mode: AdmissionMode,
) -> Result<AdmissionResult, AdmissionError> {
    budget.validate_shape()?;
    let costs = budget.validate_for(candidates)?;
    let enforce_required = mode == AdmissionMode::RequiredContext;

    if !enforce_required
        && candidates
            .units
            .iter()
            .any(|unit| unit.worldbook_id.is_none())
    {
        return Err(AdmissionError::new(
            "prompt_plan.injection_requires_worldbook_units",
            "injection allowance requires a worldbook-only candidate set",
        ));
    }
    if policy.percent < 0.0 || !policy.percent.is_finite() {
        return Err(AdmissionError::new(
            "prompt_plan.invalid_worldbook_budget",
            "worldbook policy percent must be finite and non-negative",
        ));
    }

    let policy_limit = policy.resolve_budget_tokens(Some(budget.input_limit));
    let mut global_remaining = budget.worldbook_available_tokens;
    let mut policy_remaining = policy_limit;
    let mut book_remaining = worldbook_token_budgets.clone();
    let mut selection = AdmissionSelection::default();
    let previously_admitted: BTreeSet<&str> = budget
        .admitted_non_worldbook_unit_ids
        .iter()
        .map(String::as_str)
        .collect();
    for unit in &candidates.units {
        if previously_admitted.contains(unit.unit_id.as_str()) {
            selection.retain(unit);
        }
    }
    let mut trace = candidates.trace.clone();
    trace.extend(budget.trace.iter().cloned());

    let mut worldbook_units: Vec<&PreparedUnit> = candidates
        .units
        .iter()
        .filter(|unit| unit.worldbook_id.is_some())
        .collect();
    worldbook_units.sort_by(|left, right| {
        priority(left, enforce_required).cmp(&priority(right, enforce_required))
    });

    for unit in worldbook_units.iter().copied().filter(|unit| {
        (enforce_required && unit.retention == Retention::Required) || unit.ignore_worldbook_budget
    }) {
        if trace_if_covered(unit, &selection, &mut trace) {
            continue;
        }
        let cost = *costs.get(&unit.unit_id).ok_or_else(|| {
            AdmissionError::new(
                "prompt_plan.incomplete_cost_vector",
                format!("missing unit cost: {}", unit.unit_id),
            )
        })?;
        let book_limit = unit
            .worldbook_id
            .as_ref()
            .and_then(|book_id| book_remaining.get(book_id).copied());
        let exceeds = cost > global_remaining
            || (!unit.ignore_worldbook_budget
                && (policy_remaining.is_some_and(|limit| cost > limit)
                    || book_limit.is_some_and(|limit| cost > limit)));
        if exceeds {
            let mut overflow_trace = trace;
            overflow_trace.push(AdmissionTrace {
                unit_id: unit.unit_id.clone(),
                stage: "budget".to_string(),
                reason: "required_world_info_budget_exceeded".to_string(),
                source_resource_id: Some(unit.source_resource_id.clone()),
            });
            return Err(AdmissionError::new(
                "context_limit",
                format!(
                    "required world info exceeded the available budget: {}",
                    unit.unit_id
                ),
            ));
        }
        global_remaining -= cost;
        if !unit.ignore_worldbook_budget {
            if let Some(limit) = policy_remaining.as_mut() {
                *limit -= cost;
            }
            if let (Some(book_id), Some(limit)) = (unit.worldbook_id.as_ref(), book_limit) {
                book_remaining.insert(book_id.clone(), limit - cost);
            }
        }
        selection.retain(unit);
        trace.push(AdmissionTrace {
            unit_id: unit.unit_id.clone(),
            stage: "budget".to_string(),
            reason: if unit.ignore_worldbook_budget {
                "world_info_ignore_subbudget".to_string()
            } else {
                "required_world_info_admitted".to_string()
            },
            source_resource_id: Some(unit.source_resource_id.clone()),
        });
    }

    for unit in worldbook_units.iter().copied().filter(|unit| {
        (!enforce_required || unit.retention != Retention::Required)
            && !unit.ignore_worldbook_budget
    }) {
        if trace_if_covered(unit, &selection, &mut trace) {
            continue;
        }
        let cost = *costs.get(&unit.unit_id).ok_or_else(|| {
            AdmissionError::new(
                "prompt_plan.incomplete_cost_vector",
                format!("missing unit cost: {}", unit.unit_id),
            )
        })?;
        let book_limit = unit
            .worldbook_id
            .as_ref()
            .and_then(|book_id| book_remaining.get(book_id).copied());
        let retained = cost <= global_remaining
            && policy_remaining.is_none_or(|limit| cost <= limit)
            && book_limit.is_none_or(|limit| cost <= limit);
        if retained {
            global_remaining -= cost;
            if let Some(limit) = policy_remaining.as_mut() {
                *limit -= cost;
            }
            if let (Some(book_id), Some(limit)) = (unit.worldbook_id.as_ref(), book_limit) {
                book_remaining.insert(book_id.clone(), limit - cost);
            }
            selection.retain(unit);
        }
        trace.push(AdmissionTrace {
            unit_id: unit.unit_id.clone(),
            stage: "budget".to_string(),
            reason: if retained {
                "world_info_budget_admitted".to_string()
            } else {
                "world_info_budget_exceeded".to_string()
            },
            source_resource_id: Some(unit.source_resource_id.clone()),
        });
    }

    let selected_unit_ids = candidates
        .units
        .iter()
        .filter(|unit| selection.contains(&unit.unit_id))
        .map(|unit| unit.unit_id.clone())
        .collect();
    let emissions = candidates
        .emissions
        .iter()
        .filter(|emission| selection.contains(&emission.unit_id))
        .cloned()
        .collect();

    Ok(AdmissionResult {
        candidate_digest: budget.candidate_digest.clone(),
        budget_snapshot_digest: budget.budget_snapshot_digest.clone(),
        selected_unit_ids,
        emissions,
        unit_costs: costs,
        trace,
        requires_compaction: budget.requires_compaction,
    })
}

/// Bookkeeping for accepted whole units. Ranking, charging, and result order
/// stay with the caller. A rejected unit must never publish projection keys.
#[derive(Default)]
struct AdmissionSelection {
    retained: BTreeSet<String>,
    covered: BTreeSet<UnitIdentity>,
}

impl AdmissionSelection {
    fn contains(&self, unit_id: &str) -> bool {
        self.retained.contains(unit_id)
    }

    fn covers(&self, projections: &[UnitIdentity]) -> bool {
        projections_covered(projections, |identity| self.covered.contains(identity))
    }

    fn retain(&mut self, unit: &PreparedUnit) {
        self.retained.insert(unit.unit_id.clone());
        self.covered.extend(unit.unit_projections.iter().cloned());
    }
}

fn trace_if_covered(
    unit: &PreparedUnit,
    selection: &AdmissionSelection,
    trace: &mut Vec<AdmissionTrace>,
) -> bool {
    if !selection.covers(&unit.unit_projections) {
        return false;
    }
    trace.push(AdmissionTrace {
        unit_id: unit.unit_id.clone(),
        stage: "deduplication".to_string(),
        reason: "projected_units_already_injected".to_string(),
        source_resource_id: Some(unit.source_resource_id.clone()),
    });
    true
}

/// Shared ordering for host reservations and final worldbook admission.
/// The host wire accepts priorities wider than the compiler input.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct AdmissionOrder<'a> {
    required: Reverse<bool>,
    ignore_budget: Reverse<bool>,
    tier: BudgetTier,
    priority: Reverse<i64>,
    id: &'a str,
}

pub fn admission_order(
    required: bool,
    ignore_budget: bool,
    tier: BudgetTier,
    priority: i64,
    id: &str,
) -> AdmissionOrder<'_> {
    AdmissionOrder {
        required: Reverse(required),
        ignore_budget: Reverse(ignore_budget),
        tier,
        priority: Reverse(priority),
        id,
    }
}

fn priority(unit: &PreparedUnit, enforce_required: bool) -> AdmissionOrder<'_> {
    admission_order(
        enforce_required && unit.retention == Retention::Required,
        unit.ignore_worldbook_budget,
        unit.budget_tier,
        i64::from(unit.budget_priority),
        &unit.unit_id,
    )
}

/// An unprojected unit always has its own charge.
pub fn projections_covered<T>(projections: &[T], seen: impl FnMut(&T) -> bool) -> bool {
    !projections.is_empty() && projections.iter().all(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(unit_id: &str) -> UnitIdentity {
        UnitIdentity {
            asset_id: "asset".to_string(),
            revision: "rev".to_string(),
            unit_id: unit_id.to_string(),
            scope: "scope".to_string(),
        }
    }

    fn unit(
        unit_id: &str,
        worldbook_id: Option<&str>,
        _cost: u64,
        retention: Retention,
        budget_tier: BudgetTier,
    ) -> PreparedUnit {
        PreparedUnit {
            unit_id: unit_id.to_string(),
            source_resource_id: worldbook_id.unwrap_or("resource").to_string(),
            retention,
            budget_tier,
            worldbook_id: worldbook_id.map(str::to_string),
            ignore_worldbook_budget: false,
            budget_priority: 0,
            unit_projections: Vec::new(),
        }
    }

    fn candidates(units: Vec<PreparedUnit>) -> PreparedCandidates {
        let emissions = units
            .iter()
            .map(|unit| PreparedEmission {
                emission_id: format!("e:{}", unit.unit_id),
                unit_id: unit.unit_id.clone(),
            })
            .collect();
        PreparedCandidates {
            digest: "candidate".to_string(),
            units,
            emissions,
            trace: Vec::new(),
        }
    }

    fn budget(units: &[PreparedUnit], input_limit: u64, worldbook: u64) -> AdmissionBudget {
        let emission_costs = units
            .iter()
            .enumerate()
            .map(|(index, unit)| (format!("e:{}", unit.unit_id), index as u64 + 1))
            .collect();
        AdmissionBudget {
            candidate_digest: "candidate".to_string(),
            budget_snapshot_digest: "budget".to_string(),
            layout_history_digest: "layout".to_string(),
            input_limit,
            worldbook_available_tokens: worldbook,
            emission_costs,
            admitted_non_worldbook_unit_ids: Vec::new(),
            fixed_context_cost: 0,
            non_worldbook_prompt_cost: 0,
            protected_history_cost: 0,
            requires_compaction: false,
            trace: Vec::new(),
        }
    }

    fn costs(units: &[PreparedUnit], values: &[u64]) -> AdmissionBudget {
        let mut result = budget(units, 100, 100);
        result.emission_costs = units
            .iter()
            .zip(values)
            .map(|(unit, cost)| (format!("e:{}", unit.unit_id), *cost))
            .collect();
        result
    }

    #[test]
    fn stale_candidate_digest_is_rejected() {
        let units = vec![unit(
            "wi:a",
            Some("book"),
            1,
            Retention::Optional,
            BudgetTier::Normal,
        )];
        let candidates = candidates(units.clone());
        let mut budget = budget(&units, 100, 100);
        budget.candidate_digest = "other".to_string();
        let error = budget.validate_for(&candidates).unwrap_err();
        assert_eq!(error.code, "prompt_plan.context_snapshot_stale");
    }

    #[test]
    fn required_overflow_fails_closed() {
        let units = vec![unit(
            "wi:required",
            Some("book"),
            1,
            Retention::Required,
            BudgetTier::Mandatory,
        )];
        let candidates = candidates(units.clone());
        let budget = costs(&units, &[11]);
        let mut budget = AdmissionBudget {
            worldbook_available_tokens: 10,
            ..budget
        };
        budget.input_limit = 100;
        let error = admit_candidates(
            &candidates,
            &budget,
            &WorldInfoPolicy {
                enabled: true,
                percent: 1.0,
                cap_tokens: Some(100),
                min_tokens: 0,
            },
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap_err();
        assert_eq!(error.code, "context_limit");
    }

    #[test]
    fn optional_units_drop_after_budget_is_exhausted() {
        let units = vec![
            unit(
                "wi:high",
                Some("book"),
                1,
                Retention::Optional,
                BudgetTier::High,
            ),
            unit(
                "wi:normal",
                Some("book"),
                1,
                Retention::Optional,
                BudgetTier::Normal,
            ),
        ];
        let candidates = candidates(units.clone());
        let budget = AdmissionBudget {
            worldbook_available_tokens: 6,
            ..costs(&units, &[6, 6])
        };
        let result = admit_candidates(
            &candidates,
            &budget,
            &WorldInfoPolicy {
                enabled: true,
                percent: 1.0,
                cap_tokens: Some(100),
                min_tokens: 0,
            },
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap();
        assert_eq!(result.selected_unit_ids, vec!["wi:high"]);
        assert!(result.trace.iter().any(|entry| {
            entry.unit_id == "wi:normal" && entry.reason == "world_info_budget_exceeded"
        }));
    }

    #[test]
    fn ignore_budget_bypasses_policy_and_book_limits() {
        let mut ignored = unit(
            "wi:ignored",
            Some("book"),
            1,
            Retention::Optional,
            BudgetTier::Normal,
        );
        ignored.ignore_worldbook_budget = true;
        let units = vec![ignored];
        let candidates = candidates(units.clone());
        let budget = AdmissionBudget {
            worldbook_available_tokens: 10,
            ..costs(&units, &[5])
        };
        let result = admit_candidates(
            &candidates,
            &budget,
            &WorldInfoPolicy {
                enabled: true,
                percent: 1.0,
                cap_tokens: Some(1),
                min_tokens: 0,
            },
            &BTreeMap::from([("book".to_string(), 1)]),
            AdmissionMode::RequiredContext,
        )
        .unwrap();
        assert_eq!(result.selected_unit_ids, vec!["wi:ignored"]);
        assert!(
            result
                .trace
                .iter()
                .any(|entry| entry.reason == "world_info_ignore_subbudget")
        );
    }

    #[test]
    fn frozen_adapter_maps_knowledge_metadata() {
        use crate::plan::{
            Binding, BudgetGroup, Emission, Equivalence, Frozen, Position, Role, Source,
            SourceKind, Tier, Unit,
        };

        let source = Source {
            resource_id: "book-a".to_string(),
            revision: "rev-a".to_string(),
        };
        let unit = Unit {
            id: "wi:book-a:entry-a".to_string(),
            source: source.clone(),
            source_kind: SourceKind::Knowledge,
            body: "literal".to_string(),
            role: Role::System,
            tier: Tier::Required,
            priority: 7,
            budget_group: Some(BudgetGroup {
                id: "book-a".to_string(),
                exempt: true,
            }),
            equivalent_to: vec![Equivalence {
                source: Source {
                    resource_id: "asset-a".to_string(),
                    revision: "asset-rev".to_string(),
                },
                key: "lore:[\"scope-a\",\"unit-a\"]".to_string(),
            }],
        };
        let frozen = Frozen {
            binding: Binding {
                operation_id: "op".to_string(),
                topic_id: "topic".to_string(),
                branch_revision: 0,
                history_watermark: 0,
            },
            units: vec![unit],
            emissions: vec![Emission {
                unit_id: "wi:book-a:entry-a".to_string(),
                position: Position::Tail,
                sequence: 3,
                outlet: None,
            }],
            diagnostics: Vec::new(),
            input: String::new(),
            history_replacements: BTreeMap::new(),
        };

        let prepared = PreparedCandidates::from_frozen(&frozen);
        assert_eq!(prepared.units.len(), 1);
        let mapped = &prepared.units[0];
        assert_eq!(mapped.worldbook_id.as_deref(), Some("book-a"));
        assert_eq!(mapped.retention, Retention::Required);
        assert_eq!(mapped.budget_tier, BudgetTier::Mandatory);
        assert_eq!(mapped.budget_priority, 7);
        assert!(mapped.ignore_worldbook_budget);
        assert_eq!(mapped.unit_projections[0].asset_id, "asset-a");
        assert_eq!(mapped.unit_projections[0].unit_id, "unit-a");
        assert_eq!(prepared.emissions[0].emission_id, "wi:book-a:entry-a#3");
    }

    #[test]
    fn projected_duplicate_is_skipped() {
        let mut selected = unit(
            "plain:selected",
            None,
            1,
            Retention::Optional,
            BudgetTier::Normal,
        );
        selected.unit_projections = vec![identity("p")];
        let mut duplicate = unit(
            "wi:duplicate",
            Some("book"),
            1,
            Retention::Optional,
            BudgetTier::Normal,
        );
        duplicate.unit_projections = vec![identity("p")];
        let units = vec![selected.clone(), duplicate.clone()];
        let candidates = PreparedCandidates {
            digest: "candidate".to_string(),
            units: units.clone(),
            emissions: units
                .iter()
                .map(|unit| PreparedEmission {
                    emission_id: format!("e:{}", unit.unit_id),
                    unit_id: unit.unit_id.clone(),
                })
                .collect(),
            trace: Vec::new(),
        };
        let budget = AdmissionBudget {
            admitted_non_worldbook_unit_ids: vec!["plain:selected".to_string()],
            non_worldbook_prompt_cost: 1,
            worldbook_available_tokens: 1,
            ..costs(&units, &[1, 1])
        };
        let result = admit_candidates(
            &candidates,
            &budget,
            &WorldInfoPolicy {
                enabled: true,
                percent: 1.0,
                cap_tokens: Some(100),
                min_tokens: 0,
            },
            &BTreeMap::new(),
            AdmissionMode::RequiredContext,
        )
        .unwrap();
        assert_eq!(result.selected_unit_ids, vec!["plain:selected"]);
        assert!(result.trace.iter().any(|entry| {
            entry.unit_id == "wi:duplicate" && entry.reason == "projected_units_already_injected"
        }));
    }

    #[test]
    fn only_retained_units_cover_all_exact_projections() {
        let projected = |unit_id, tier, projections| {
            let mut row = unit(unit_id, Some("book"), 0, Retention::Optional, tier);
            row.unit_projections = projections;
            row
        };
        let original = identity("projected");
        let mut later_revision = original.clone();
        later_revision.revision = "later".into();
        let units = vec![
            projected(
                "wi:partial",
                BudgetTier::Normal,
                vec![original.clone(), later_revision.clone()],
            ),
            projected("wi:expensive", BudgetTier::High, vec![original.clone()]),
            projected("wi:accept", BudgetTier::Normal, vec![original]),
            projected("wi:duplicate", BudgetTier::Low, vec![later_revision]),
        ];
        let budget = AdmissionBudget {
            worldbook_available_tokens: 2,
            ..costs(&units, &[1, 3, 1, 1])
        };
        let result = admit_candidates(
            &candidates(units),
            &budget,
            &WorldInfoPolicy::default(),
            &BTreeMap::new(),
            AdmissionMode::InjectionAllowance,
        )
        .unwrap();

        assert_eq!(result.selected_unit_ids, ["wi:partial", "wi:accept"]);
        assert_eq!(
            result
                .emissions
                .iter()
                .map(|emission| emission.emission_id.as_str())
                .collect::<Vec<_>>(),
            ["e:wi:partial", "e:wi:accept"],
        );
        assert_eq!(
            result
                .trace
                .iter()
                .map(|row| (
                    row.unit_id.as_str(),
                    row.reason.as_str(),
                    row.source_resource_id.as_deref(),
                ))
                .collect::<Vec<_>>(),
            [
                ("wi:expensive", "world_info_budget_exceeded", Some("book")),
                ("wi:accept", "world_info_budget_admitted", Some("book")),
                ("wi:partial", "world_info_budget_admitted", Some("book")),
                (
                    "wi:duplicate",
                    "projected_units_already_injected",
                    Some("book")
                ),
            ],
        );
    }

    #[test]
    fn injection_mode_rejects_non_worldbook_units() {
        let units = vec![unit(
            "plain",
            None,
            1,
            Retention::Optional,
            BudgetTier::Normal,
        )];
        let candidates = candidates(units.clone());
        let budget = costs(&units, &[1]);
        let error = admit_candidates(
            &candidates,
            &budget,
            &WorldInfoPolicy::default(),
            &BTreeMap::new(),
            AdmissionMode::InjectionAllowance,
        )
        .unwrap_err();
        assert_eq!(error.code, "prompt_plan.injection_requires_worldbook_units");
    }

    #[test]
    fn policy_respects_min_and_cap() {
        let policy = WorldInfoPolicy {
            enabled: true,
            percent: 0.1,
            cap_tokens: Some(20),
            min_tokens: 15,
        };
        assert_eq!(policy.resolve_budget_tokens(Some(100)), Some(15));
        assert_eq!(policy.resolve_budget_tokens(Some(1000)), Some(20));
        assert_eq!(policy.resolve_budget_tokens(None), None);
        assert_eq!(
            WorldInfoPolicy::default().resolve_budget_tokens(Some(100)),
            None
        );
    }
}
