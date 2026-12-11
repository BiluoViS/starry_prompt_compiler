use serde_json::{Value, json};
use starry_prompt_compiler::{Frozen, compile};

fn input(ordinal: u32) -> Value {
    let fixtures: Value = serde_json::from_str(include_str!("shell_projection.json")).unwrap();
    let mut input = fixtures[ordinal.to_string()].clone();
    input["binding"] =
        json!({"operation_id":"op","topic_id":"topic_1","branch_revision":1,"history_watermark":1});
    input["current_input"] = json!("hello");
    input["history"] = json!([{"id":"prior","role":"assistant","text":"older reply","depth":1}]);
    input
}

fn run(ordinal: u32, label: &str, input: &Value) -> Frozen {
    let result = compile(&serde_json::from_value(input.clone()).unwrap()).unwrap();
    eprintln!(
        "REMAINING14 {}",
        json!({"ordinal":ordinal,"variant":label,"input":input,"output":result})
    );
    result
}

fn ids(result: &Frozen) -> Vec<&str> {
    result
        .emissions
        .iter()
        .map(|e| e.unit_id.as_str())
        .collect()
}

#[test]
fn ordinal_68_default_shell_and_empty_anchor_order() {
    let mut input = input(68);
    let plain = run(68, "original", &input);
    assert_eq!(
        ids(&plain),
        [
            "local_systemPrompt_0",
            "local_characterDescription_2",
            "local_characterPersonality_3",
            "local_characterScenario_4",
            "local_postHistoryInstructions_10"
        ]
    );
    // Empty bodies are not provider messages. Make just those slots observable.
    for block in input["blocks"].as_array_mut().unwrap() {
        if plain.diagnostics.iter().any(|d| {
            d.id == block["id"].as_str().unwrap()
                && d.reason == starry_prompt_compiler::Reason::EmptyExpansion
        }) {
            block["template"] = block["marker"].clone();
        }
    }
    let visible = run(68, "empty_slot_witnesses", &input);
    assert_eq!(
        ids(&visible),
        [
            "local_systemPrompt_0",
            "local_persona_1",
            "local_characterDescription_2",
            "local_characterPersonality_3",
            "local_characterScenario_4",
            "local_exampleMessages_5",
            "local_worldInfo_6",
            "local_authorNote_7",
            "local_worldInfoAfter_9",
            "local_postHistoryInstructions_10"
        ]
    );
}

#[test]
fn ordinal_69_projected_book_positions_and_visible_example() {
    let mut input = input(69);
    assert!(ids(&run(69, "unmatched_original_text", &input)).is_empty());
    // The historical planner received preselected entries. Activate them via
    // the public matcher rather than forcing constant=true.
    input["current_input"] = json!("hello key");
    for entry in input["knowledge"]["books"][0]["entries"]
        .as_array_mut()
        .unwrap()
    {
        entry["scan_depth"] = json!(1);
    }
    let selected = run(69, "original_markers_matched", &input);
    assert_eq!(
        ids(&selected),
        [
            "wi:wb_1:before",
            "wi:wb_1:em_top",
            "wi:wb_1:em_bottom",
            "wi:wb_1:outlet",
            "wi:wb_1:after"
        ]
    );
    assert_eq!(
        selected.emissions[3].outlet.as_deref(),
        Some("customWorldInfoOutlet")
    );
    for (i, body) in [(0, "SYS"), (1, "VISIBLE EXAMPLE"), (4, "AFTER ANCHOR")] {
        let block = &mut input["blocks"][i];
        block["kind"] = json!("custom");
        block["template"] = json!(body);
    }
    let visible = run(69, "nonempty_anchor_witnesses", &input);
    assert_eq!(
        ids(&visible),
        [
            "wi:wb_1:before",
            "systemPrompt",
            "wi:wb_1:em_top",
            "exampleMessages",
            "wi:wb_1:em_bottom",
            "wi:wb_1:outlet",
            "worldInfoAfter",
            "wi:wb_1:after"
        ]
    );
}
