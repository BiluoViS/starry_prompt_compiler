//! Coverage retained when the App retires its Dart-only behavior runner.
//! The historical behavior_v1 JSONs remain read-only evidence. These tests
//! assert the surviving behavior through the public Rust compiler contract;
//! they do not recreate the old Dart wire format or its message assembly.

use serde_json::{Value, json};
use starry_prompt_compiler::{CompileInput, Frozen, Position, Reason, Role, SourceKind, compile};

fn source(id: &str) -> Value {
    json!({"resource_id": id, "revision": "fixture-r1"})
}

fn request() -> Value {
    json!({
        "binding": {
            "operation_id": "op-fixture", "topic_id": "topic-fixture",
            "branch_revision": 1, "history_watermark": 1
        },
        "speaker": {"name": "Char"},
        "environment": {},
        "current_input": "hello castle",
        "history": [{"id": "h1", "role": "assistant", "text": "older reply", "depth": 1}],
        "generation": "chat"
    })
}

fn block(id: &str, kind: &str, template: &str, sort_order: i32) -> Value {
    json!({
        "id": id, "source": source("profile"), "kind": kind,
        "template": template, "sort_order": sort_order
    })
}

fn run(data: Value) -> Frozen {
    compile(&serde_json::from_value::<CompileInput>(data).unwrap()).unwrap()
}

// A01/A02/A03/A04: real empty-slot card sources, labels, nondeclaration
// ordering and filtering must not regress when the old planner test goes away.
#[test]
fn card_fields_order_and_disabled_block_are_preserved() {
    let mut input = request();
    input["speaker"]["card"] = json!({
        "source": source("character_1"), "name": "Char",
        "system_prompt": "You are Char, sourced from the character.",
        "description": "A brave knight.", "personality": "Loyal and stern.",
        "scenario": "In a castle.", "examples": "Char: For honor!"
    });
    let mut hidden = block("disabled_custom", "custom", "NEVER EMIT", 1);
    hidden["disabled"] = json!(true);
    input["blocks"] = json!([
        block("exm", "examples", "", 50),
        block("desc", "character_description", "", 20),
        block("third", "custom", "THIRD", 80),
        hidden,
        block("sys", "system_prompt", "", 0),
        block("scen", "character_scenario", "", 40),
        block("first", "custom", "FIRST", 60),
        block("pers", "character_personality", "", 30),
        block("second", "custom", "SECOND", 70)
    ]);
    let result = run(input);
    assert_eq!(
        result
            .units
            .iter()
            .map(|unit| (unit.id.as_str(), unit.body.as_str()))
            .collect::<Vec<_>>(),
        [
            ("sys", "You are Char, sourced from the character."),
            ("desc", "Description:\nA brave knight."),
            ("pers", "Personality:\nLoyal and stern."),
            ("scen", "Scenario:\nIn a castle."),
            ("exm", "Example dialogue:\nChar: For honor!"),
            ("first", "FIRST"),
            ("second", "SECOND"),
            ("third", "THIRD")
        ]
    );
    assert!(result.units[..5].iter().all(
        |unit| unit.source_kind == SourceKind::Card && unit.source.resource_id == "character_1"
    ));
    assert!(
        result
            .emissions
            .iter()
            .all(|row| row.position == Position::BeforeHistory)
    );
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.id == "disabled_custom"
                && diagnostic.reason == Reason::BlockDisabled)
    );
    assert_eq!(result.input, "hello castle");
    assert!(result.history_replacements.is_empty());
}

// A08/B01/B02: profile blocks follow the history marker; persona and the
// independently sourced depth prompt carry the actual role/position.
#[test]
fn history_relative_blocks_and_card_depth_preserve_roles_and_sources() {
    let mut input = request();
    input["speaker"]["card"] = json!({
        "source": source("character_1"), "name": "Char",
        "system_prompt": "You are Char.", "description": "A brave knight.",
        "depth_prompt": {"text": "[Remember: stay in character]", "depth": 2, "role": "system"}
    });
    input["persona"] = json!({
        "source": source("persona_1"), "name": "Alice",
        "description": "A curious traveler.", "position": "before_character", "role": "system"
    });
    let mut history = block("history", "marker", "", 30);
    history["marker"] = json!("history");
    input["blocks"] = json!([
        block("tail", "custom", "TAIL_AFTER_HISTORY", 50),
        history,
        block("desc", "character_description", "", 20),
        block("sys", "system_prompt", "", 0)
    ]);
    let result = run(input);
    assert_eq!(
        result
            .emissions
            .iter()
            .map(|row| (row.unit_id.as_str(), row.position.clone()))
            .collect::<Vec<_>>(),
        [
            ("sys", Position::BeforeHistory),
            ("persona:persona_1", Position::BeforeHistory),
            ("desc", Position::BeforeHistory),
            ("tail", Position::AfterHistory),
            (
                "character_depth_prompt:character_1",
                Position::Depth { depth: 2 }
            )
        ]
    );
    let persona = result
        .units
        .iter()
        .find(|unit| unit.id == "persona:persona_1")
        .unwrap();
    assert_eq!(
        persona.body,
        "The user is Alice.\nUser description: A curious traveler."
    );
    assert_eq!(persona.source_kind, SourceKind::Persona);
    let depth = result
        .units
        .iter()
        .find(|unit| unit.id == "character_depth_prompt:character_1")
        .unwrap();
    assert_eq!(depth.body, "[Remember: stay in character]");
    assert_eq!(depth.role, Role::System);
    assert_eq!(depth.source.resource_id, "character_1");
    assert_eq!(depth.source.revision, "fixture-r1");
    assert_eq!(depth.source_kind, SourceKind::Card);
}

// C04/C05: real matched authored knowledge must be placed on the right sides
// of an explicit author note, not silently attached to the system marker.
// The old fixture also covered an absent note, for which the current compiler
// creates an empty positional anchor without emitting an artificial message.
#[test]
fn matched_knowledge_wraps_the_author_note_and_works_without_note_text() {
    let mut input = request();
    let mut note = block("note", "custom", "AUTHOR NOTE", 10);
    note["marker"] = json!("authorNote");
    let mut history = block("history", "marker", "", 20);
    history["marker"] = json!("history");
    let sys = block("sys", "system_prompt", "You are Char.", 0);
    input["knowledge"] = json!({
        "books": [{"id": "wb_1", "revision": "book-r1", "entries": [
            {"id": "wi_antop", "keys": ["castle"], "scan_depth": 1,
             "comment": "AN Top Note", "text": "A prophecy speaks of dawn.",
             "output": {"placement": {"kind": "before", "anchor": "authorNote"}}},
            {"id": "wi_anbottom", "keys": ["castle"], "scan_depth": 1,
             "comment": "AN Bottom Note", "text": "An epilogue closes the tale.",
             "output": {"placement": {"kind": "after", "anchor": "authorNote"}}},
            {"id": "unmatched", "keys": ["volcano"], "scan_depth": 1, "text": "NEVER MATCH"}
        ]}]
    });
    input["blocks"] = json!([history.clone(), note, sys.clone()]);
    let explicit = run(input.clone());
    assert_eq!(
        explicit
            .emissions
            .iter()
            .map(|row| row.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["sys", "wi:wb_1:wi_antop", "note", "wi:wb_1:wi_anbottom"]
    );
    assert_eq!(
        explicit.units[1].body,
        "[AN Top Note]\nA prophecy speaks of dawn."
    );
    assert_eq!(
        explicit.units[3].body,
        "[AN Bottom Note]\nAn epilogue closes the tale."
    );
    assert!(
        explicit
            .emissions
            .iter()
            .all(|row| row.position == Position::BeforeHistory)
    );
    input["blocks"] = json!([history, sys]);
    let absent = run(input);
    assert_eq!(
        absent
            .emissions
            .iter()
            .map(|row| row.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["sys", "wi:wb_1:wi_antop", "wi:wb_1:wi_anbottom"]
    );
    assert!(
        absent
            .emissions
            .iter()
            .all(|row| row.position == Position::BeforeHistory)
    );
}

// E02: the current overlay targets canonical source identities, independently
// of presentation/block IDs; removing the old runner must not lose that path.
#[test]
fn resource_overlay_disables_only_the_matching_authored_source() {
    let mut input = request();
    let system = block("sys", "system_prompt", "You are Char.", 0);
    let mut note = block("an", "custom", "Keep the tone light.", 1);
    note["source"] = source("author-note-resource");
    note["marker"] = json!("authorNote");
    let independent = block("author-note-resource", "custom", "KEEP", 2);
    input["blocks"] = json!([system, note, independent]);
    let original = run(input.clone());
    assert_eq!(
        original
            .units
            .iter()
            .map(|u| u.body.as_str())
            .collect::<Vec<_>>(),
        ["You are Char.", "Keep the tone light.", "KEEP"]
    );
    input["session_overlay"] = json!({"resource_ids": ["author-note-resource"]});
    let filtered = run(input);
    assert_eq!(
        filtered
            .emissions
            .iter()
            .map(|row| row.unit_id.as_str())
            .collect::<Vec<_>>(),
        ["sys", "author-note-resource"]
    );
    assert_eq!(
        filtered
            .units
            .iter()
            .map(|u| u.body.as_str())
            .collect::<Vec<_>>(),
        ["You are Char.", "KEEP"]
    );
    assert!(
        filtered
            .diagnostics
            .iter()
            .any(|d| d.id == "an" && d.reason == Reason::SessionDisableOverlay)
    );
}
