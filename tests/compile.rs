use serde_json::{Value, json};
use starry_prompt_compiler::{
    CompileInput, Error, Position, Reason, Role, SourceKind, Tier, compile, opening,
};

fn source(id: &str) -> Value {
    json!({"resource_id": id, "revision": "fixed-7"})
}

fn request() -> Value {
    json!({
        "binding": {"operation_id": "operation-7", "topic_id": "topic-B", "branch_revision": 7, "history_watermark": 12},
        "current_input": "🙂猫猫 {{time}}",
        "speaker": {"name": "Work assistant"},
        "persona": {"source": source("operator"), "name": "Bell", "position": "in_system_prompt", "description": "Editor"},
        "environment": {
            "time": {"time": "14:35"},
            "variables": {"global": {"n": 0}}
        },
        "history": [
            {"id": "u1", "role": "user", "text": "old 猫猫", "depth": 2},
            {"id": "a1", "role": "assistant", "text": "previous answer", "depth": 1}
        ]
    })
}

fn block(id: &str, kind: &str, template: &str, sort_order: i32) -> Value {
    json!({"id": id, "source": source("profile"), "kind": kind, "template": template, "sort_order": sort_order})
}

#[test]
fn assistant_uses_persona_but_no_card_and_only_one_branch_input() {
    let mut data = request();
    data["blocks"] = json!([
        block("system", "system_prompt", "{{char}} writes for {{user}} at {{time}}; input {{input}}", 0),
        {"id": "history", "kind": "marker", "marker": "history", "source": source("profile"), "sort_order": 10},
        block("post", "post_history", "Remember {{lastCharMessage}}.", 15)
    ]);
    data["regex"] = json!({
        "enabled": true, "placements": ["user_input"],
        "rules": [{
            "id": "animals", "pattern": r"(?<animal>猫)\k<animal>", "replacement": "$<animal>",
            "placements": ["user_input"], "prompt_only": true, "min_depth": 2, "max_depth": 2
        }]
    });
    let request: CompileInput = serde_json::from_value(data).unwrap();
    let result = compile(&request).unwrap();
    assert_eq!(result.binding, request.binding);
    assert_eq!(
        result
            .units
            .iter()
            .map(|unit| unit.body.as_str())
            .collect::<Vec<_>>(),
        [
            "Work assistant writes for Bell at 14:35; input 🙂猫猫 {{time}}",
            "User persona:\nEditor",
            "Remember previous answer."
        ]
    );
    assert_eq!(result.units[1].source_kind, SourceKind::Persona);
    assert_eq!(result.units[0].tier, Tier::Required);
    assert_eq!(result.input, "🙂猫 {{time}}");
    assert_eq!(result.history_replacements.len(), 1);
    assert_eq!(result.history_replacements["u1"], "old 猫");
    assert_eq!(
        result.emissions.last().unwrap().position,
        Position::AfterHistory
    );
}

#[test]
fn gates_periodic_and_generation_and_reports_locked_override_without_text() {
    let mut data = request();
    data["persona"]["system_override"] = json!("override");
    data["session_overlay"] = json!({"block_ids": ["hidden"]});
    let mut system = block("system", "system_prompt", "guarded source", 0);
    system["locked"] = json!(true);
    let mut skip = block("other-mode", "custom", "QUIET MODE", 2);
    skip["generation_triggers"] = json!(["quiet"]);
    data["blocks"] = json!([system, skip, block("hidden", "custom", "DISABLED", 3)]);
    data["periodic"] = json!([
        {"interval": 3, "block": block("every-three", "custom", "now", 10)},
        {"interval": 2, "block": block("every-two", "custom", "later", 10)}
    ]);
    let result = compile(&serde_json::from_value(data.clone()).unwrap()).unwrap();
    assert_eq!(
        result
            .units
            .iter()
            .map(|unit| unit.id.as_str())
            .collect::<Vec<_>>(),
        ["system", "every-three"]
    );
    assert_eq!(result.units[0].body, "guarded source");
    for reason in [
        Reason::LockedOrForbidOverride,
        Reason::GenerationTriggerMismatch,
        Reason::SessionDisableOverlay,
    ] {
        assert!(result.diagnostics.iter().any(|item| item.reason == reason));
    }
    let diagnostic = serde_json::to_string(&result.diagnostics).unwrap();
    assert!(!diagnostic.contains("guarded source") && !diagnostic.contains("QUIET MODE"));
    // A tool call and result count for cadence without becoming scannable text.
    data["history_positions"] = json!(4);
    let real_positions = compile(&serde_json::from_value(data).unwrap()).unwrap();
    assert!(
        !real_positions
            .units
            .iter()
            .any(|unit| unit.id == "every-three")
    );
}

#[test]
fn renders_one_body_twice_and_preserves_depth_and_outlet_order() {
    let mut data = request();
    let mut repeated = block("repeat", "custom", "n={{incvar::n}}", 0);
    repeated["additional_placements"] = json!([{"kind": "tail"}]);
    data["persona"] = Value::Null;
    data["blocks"] = json!([
        repeated,
        {"id": "history-marker", "kind": "marker", "marker": "history", "source": source("profile"), "sort_order": 10},
        {"id": "guide-marker", "kind": "marker", "marker": "guide", "source": source("profile"), "sort_order": 4},
        {"id": "outlet", "template": "outlet n={{getvar::n}}", "source": source("profile"), "placement": {"kind":"outlet", "name":"guide"}},
        {"id": "missing-outlet", "template": "DONT SHOW {{incvar::n}}", "source": source("profile"), "placement": {"kind":"outlet", "name":"missing"}},
        {"id": "shallow", "template": "depth n={{getvar::n}}", "source": source("profile"), "placement": {"kind":"depth", "depth":2}, "role":"assistant", "injection_order": 3},
        {"id": "shallow-first", "template": "system n={{getvar::n}}", "source": source("profile"), "placement": {"kind":"depth", "depth":2}, "role":"system", "injection_order": 3}
    ]);
    let result = compile(&serde_json::from_value(data).unwrap()).unwrap();
    assert_eq!(
        result
            .emissions
            .iter()
            .map(|row| (row.unit_id.as_str(), &row.position))
            .collect::<Vec<_>>(),
        [
            ("repeat", &Position::BeforeHistory),
            ("outlet", &Position::BeforeHistory),
            ("shallow-first", &Position::Depth { depth: 2 }),
            ("shallow", &Position::Depth { depth: 2 }),
            ("repeat", &Position::Tail),
        ]
    );
    assert_eq!(result.emissions[1].outlet.as_deref(), Some("guide"));
    for unit in result.units {
        assert!(unit.body.ends_with("n=1"), "{}", unit.id);
    }
    assert!(
        result
            .diagnostics
            .iter()
            .any(|item| item.reason == Reason::MissingOutletAnchor && item.id == "missing-outlet")
    );
}

#[test]
fn routes_named_outlets_after_scaffold_content_without_duplicating_markers() {
    let mut data = request();
    data["persona"] = Value::Null;
    data["knowledge"] = json!({
        "books": [{"id": "book", "revision": "r1", "entries": [
            {"id": "later", "text": "LATER", "constant": true, "insertion_order": 5,
                "output": {"placement": {"kind": "outlet", "name": "worldInfo"}}},
            {"id": "earlier", "text": "EARLIER", "constant": true, "insertion_order": 1,
                "output": {"placement": {"kind": "outlet", "name": "worldInfo"}}}
        ]}]
    });
    let mut scaffold = block("scaffold", "custom", "INTRO", 1);
    scaffold["marker"] = json!("worldInfo");
    let control = block("neighbor", "custom", "NEIGHBOR", 2);
    let mut marker = block("explicit", "marker", "", 3);
    marker["marker"] = json!("worldInfo");
    data["blocks"] = json!([scaffold.clone(), control.clone()]);
    let compile = |data: &Value| compile(&serde_json::from_value(data.clone()).unwrap()).unwrap();
    let frozen = compile(&data);
    assert_eq!(
        frozen
            .emissions
            .iter()
            .map(|e| e.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["scaffold", "wi:book:earlier", "wi:book:later", "neighbor"]
    );
    assert!(frozen.diagnostics.is_empty());

    data["blocks"] = json!([scaffold.clone(), control.clone(), marker]);
    let frozen = compile(&data);
    assert_eq!(
        frozen
            .emissions
            .iter()
            .map(|e| e.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["scaffold", "neighbor", "wi:book:earlier", "wi:book:later"]
    );

    scaffold["disabled"] = json!(true);
    data["blocks"] = json!([scaffold, control]);
    let frozen = compile(&data);
    assert_eq!(frozen.emissions.len(), 1);
    assert_eq!(frozen.emissions[0].unit_id, "neighbor");
    assert_eq!(
        frozen
            .diagnostics
            .iter()
            .filter(|d| d.reason == Reason::MissingOutletAnchor)
            .count(),
        2
    );
}

#[test]
fn persona_depth_uses_zero_injection_order_then_role_precedence() {
    let mut data = request();
    data["persona"]["position"] = json!("depth");
    data["persona"]["depth"] = json!(1);
    data["persona"]["role"] = json!("user");
    data["blocks"] = json!([
        {"id": "high-assistant", "source": source("profile"), "template": "HIGH",
         "placement": {"kind":"depth", "depth":1}, "role":"assistant", "injection_order":2},
        {"id": "zero-system", "source": source("profile"), "template": "ZERO",
         "placement": {"kind":"depth", "depth":1}, "role":"system", "injection_order":0, "sort_order":2000},
        {"id": "negative", "source": source("profile"), "template": "NEGATIVE",
         "placement": {"kind":"depth", "depth":1}, "role":"system", "injection_order":-1}
    ]);
    let frozen = compile(&serde_json::from_value(data).unwrap()).unwrap();
    assert_eq!(
        frozen
            .emissions
            .iter()
            .map(|e| e.unit_id.as_str())
            .collect::<Vec<_>>(),
        [
            "high-assistant",
            "zero-system",
            "persona:operator",
            "negative"
        ]
    );
    assert!(
        frozen
            .emissions
            .iter()
            .all(|e| e.position == Position::Depth { depth: 1 })
    );
    assert_eq!(frozen.units[2].role, Role::User);
}

#[test]
fn persona_keeps_author_note_adjacency_without_an_explicit_marker() {
    let mut data = request();
    data["blocks"] = json!([block("system", "system_prompt", "PRE_SHELL", 1)]);
    let mut note = block("author_note", "custom", "NOTE", 1100);
    note["marker"] = json!("authorNote");
    note["placement"] = json!({"kind": "before_history"});
    note["injection_order"] = json!(1);
    data["periodic"] = json!([{"interval": 1, "block": note}]);
    for (position, expected) in [
        (
            "before_author_note",
            ["system", "persona:operator", "author_note"],
        ),
        (
            "after_author_note",
            ["system", "author_note", "persona:operator"],
        ),
    ] {
        data["persona"]["position"] = json!(position);
        let frozen = compile(&serde_json::from_value(data.clone()).unwrap()).unwrap();
        assert_eq!(
            frozen
                .emissions
                .iter()
                .map(|e| e.unit_id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(
            frozen
                .emissions
                .iter()
                .all(|e| e.position == Position::BeforeHistory)
        );
    }

    let mut metadata = block("metadata", "custom", "SESSION", 5);
    metadata["placement"] = json!({"kind": "before_history"});
    metadata["injection_order"] = json!(0);
    data["blocks"].as_array_mut().unwrap().push(metadata);
    data["persona"]["position"] = json!("before_author_note");
    let frozen = compile(&serde_json::from_value(data).unwrap()).unwrap();
    assert_eq!(
        frozen
            .emissions
            .iter()
            .map(|e| e.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["system", "metadata", "persona:operator", "author_note"]
    );
}

#[test]
fn card_and_eligible_skill_share_one_field_evaluation_and_opening_is_pure() {
    let mut data = request();
    data["persona"] = Value::Null;
    data["speaker"]["card"] = json!({
        "source": source("card-A"), "name": "Starry", "display_version": "7",
        "examples": "{{char}}: {{incvar::n}}", "first_message": "Welcome {{user}} at {{time}}."
    });
    data["blocks"] = json!([
        block("examples", "examples", "", 1),
        block("unrelated", "custom", "Example dialogue:\nStarry: 1", 3),
        block("later", "post_history", "n={{getvar::n}}", 10)
    ]);
    data["projections"] = json!([{
        "id": "skill-example", "source": source("skill-A"), "card": source("card-A"), "field":"examples",
        "text": "{{char}}: {{incvar::n}}", "position": {"kind":"tail"}
    }]);
    let input: CompileInput = serde_json::from_value(data.clone()).unwrap();
    let result = compile(&input).unwrap();
    let find = |id| result.units.iter().find(|unit| unit.id == id).unwrap();
    assert_eq!(find("examples").body, "Example dialogue:\nStarry: 1");
    assert_eq!(find("examples").body, find("skill-example").body);
    assert_eq!(
        find("examples").equivalent_to,
        find("skill-example").equivalent_to
    );
    assert!(find("unrelated").equivalent_to.is_empty());
    assert_eq!(find("skill-example").role, Role::User);
    assert_eq!(find("later").body, "n=1");
    assert_eq!(
        opening(
            &input.speaker.card.as_ref().unwrap().first_message,
            &input.speaker,
            None,
            &input.binding.topic_id,
            &input.environment
        )
        .unwrap(),
        "Welcome User at 14:35."
    );
    data["projections"][0]["card"]["revision"] = json!("stale");
    assert_eq!(
        compile(&serde_json::from_value(data).unwrap()),
        Err(Error::InvalidInput("projection_source_mismatch"))
    );
}

#[test]
fn locked_knowledge_cannot_match_or_seed_recursion_or_expose_diagnostics() {
    let mut data = request();
    data["knowledge"] = json!({
        "books": [{"id": "north", "revision": "known", "entries": [
            {"id": "closed", "text": "secret seed", "keys": ["猫"], "constant": true, "eligibility": {"min_stage":"late"}},
            {"id": "dependent", "text": "SPOILER", "keys": ["secret seed"]},
            {"id": "public", "text": "North gate", "constant": true, "output": {"placement": {"kind":"depth", "depth":2},"tier":"high","priority":4,"exempt":true}}
        ]}]
    });
    let result = compile(&serde_json::from_value(data).unwrap()).unwrap();
    let knowledge: Vec<_> = result
        .units
        .iter()
        .filter(|item| item.source_kind == SourceKind::Knowledge)
        .collect();
    assert_eq!(knowledge.len(), 1);
    let unit = knowledge[0];
    assert_eq!(unit.id, "wi:north:public");
    assert_eq!(unit.body, "[World Info]\nNorth gate");
    assert_eq!(unit.priority, 4);
    assert!(unit.budget_group.as_ref().unwrap().exempt);
    let diagnostic = serde_json::to_string(&result.diagnostics).unwrap();
    assert!(!diagnostic.contains("closed") && !diagnostic.contains("dependent"));
}
