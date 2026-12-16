use serde_json::{Value, json};
use starry_prompt_compiler::template::fixed::{Input, compile};

fn fixture() -> Value {
    json!({
        "request":{
            "user":"N","description":"{{user}}:{{getvar::tag}}",
            "chat":{"last_user_message":"{{char}}"},
            "variables":{"tag":"{{input}}"},
            "blocks":[
                {"kind":"role","text":"{{char.name}} {{char.nickname}} {{char.description}} {{char.depth_prompt.text}}"},
                {"kind":"custom","text":"{{persona_description}} {{lastUserMessage}} 港港 港"}
            ],
            "rules":[{"pattern":"(港+)","flags":"imsu","replacement":"$1:$&:{{match}}:$$"}]
        },
        "card":{"name":"港","nickname":"N","description":"Hi {{user}}","depth_prompt.text":"T"},
        "time":{},"seed":55
    })
}
fn run(value: Value) -> Result<Vec<String>, ()> {
    let input: Input = serde_json::from_value(value).map_err(|_| ())?;
    compile(input).map(|o| o.texts).map_err(|_| ())
}

#[test]
fn only_enabled_fields_render_once_and_regex_skips_role() {
    assert_eq!(
        run(fixture()).unwrap(),
        ["港 N Hi N T", "N:{{input}} {{char}} 港港:港港:港港:$ 港"]
    );
    let mut v = fixture();
    v["request"]["rules"][0]["flags"] = json!("gimsu");
    assert!(run(v).unwrap()[1].ends_with("港港:港港:港港:$ 港:港:港:$"));
}

#[test]
fn unsupported_and_unused_context_is_not_accepted() {
    for extra in [
        json!({"chat":{"input":"not in authored source"}}),
        json!({"chat":{"last_user_message":["not a string"]}}),
        json!({"variables":{"Tag":"wrong case"}}),
        json!({"chat":{"history":[]}}),
        json!({"card":{"name":"replacement"}}),
        json!({"rules":[{"pattern":"x","flags":"gg","replacement":""}]}),
        json!({"rules":[{"pattern":"(","flags":"","replacement":""}]}),
        json!({"rules":[{"pattern":"x","flags":"","replacement":"$<name>"}]}),
    ] {
        let mut v = fixture();
        v["request"]
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(run(v).is_err());
    }
    for macro_text in [
        "{{if::no::{{last_user_message}}}}",
        "{{pick::{{lastUserMessage}}::x}}",
        "{{char.owner_user_id}}",
        "{{setvar::a::b}}",
    ] {
        let mut v = fixture();
        v["request"]["blocks"][1]["text"] = json!(macro_text);
        assert!(run(v).is_err());
    }
}

#[test]
fn preset_static_conditions_are_scoped_and_lazy() {
    let mut v = fixture();
    v["request"]["chat"] = json!({});
    v["request"]["blocks"][1]["text"] = json!(
        "{{if::char.nickname::{{newline}}{{char.nickname}}::}}{{trim}}{{if::char.personality::yes::none}}{{if::persona_description::P::}}"
    );
    assert_eq!(run(v).unwrap()[1], "\nNnoneP");
}

#[test]
fn preset_aliases_clock_and_empty_duration() {
    let mut v = fixture();
    v["request"]["chat"] = json!({});
    v["time"] = json!({"date":"2026-12-16", "time":"03:00", "weekday":"Wednesday"});
    v["request"]["blocks"][1]["text"] = json!(
        "{{date}} {{time}} {{weekday}} {{idle_duration}}{{newline}}{{char.personality}}{{char.example_messages}}{{char.scenario}}{{char.system_prompt}}{{char.post_history_instructions}}{{trim}}"
    );
    assert_eq!(run(v).unwrap()[1], "2026-12-16 03:00 Wednesday 0\n");
}
