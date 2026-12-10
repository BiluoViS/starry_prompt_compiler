use serde_json::{Value, json};
use starry_prompt_compiler::Error;
use starry_prompt_compiler::template::{
    TemplateContext, TemplateEnvironment, TemplateState, TemplateTime, TemplateVariables,
};
use std::collections::BTreeMap;

fn render(text: &str) -> String {
    TemplateState::new(&TemplateEnvironment::default())
        .unwrap()
        .expand(text, &TemplateContext::default())
        .unwrap()
}

fn with_draws(draws: Vec<u64>) -> TemplateEnvironment {
    TemplateEnvironment {
        random_draws: draws,
        ..TemplateEnvironment::default()
    }
}

#[test]
fn user_character_history_and_utility_aliases() {
    let ctx = TemplateContext {
        user_name: "Alice".into(),
        user_description: "A curious traveler.".into(),
        character_name: "Char".into(),
        character_description: "A wise mentor.".into(),
        character_personality: "calm".into(),
        character_scenario: "a quiet library".into(),
        character_first_message: "Welcome.".into(),
        character_examples: "Char: Hi.".into(),
        character_system_prompt: "Be helpful.".into(),
        character_version: "1.0".into(),
        post_history_instructions: "Stay in character.".into(),
        chat_id: "chat-1".into(),
        message_count: 3,
        last_message: "last".into(),
        last_user_message: "from-user".into(),
        last_character_message: "from-char".into(),
        current_input: "hello there".into(),
        original_prompt: "ORIGINAL".into(),
        idle_duration: 42,
    };
    let env = TemplateEnvironment::default();
    let mut state = TemplateState::new(&env).unwrap();
    for (text, expected) in [
        ("", ""),
        ("Hi {{USER}} and {{persona}}", "Hi Alice and Alice"),
        (
            "{{user_description}}|{{persona_description}}",
            "A curious traveler.|A curious traveler.",
        ),
        (
            "{{Char}}/{{charname}}/{{char_version}}/{{VERSION}}",
            "Char/Char/1.0/1.0",
        ),
        (
            concat!(
                "{{description}}|{{personality}}|{{scenario}}|{{first_mes}}|",
                "{{greeting}}|{{mes_example}}|{{examples}}|{{system_prompt}}|",
                "{{char_system_prompt}}|{{post_history_instructions}}|{{jailbreak}}",
            ),
            concat!(
                "A wise mentor.|calm|a quiet library|Welcome.|Welcome.|Char: Hi.|",
                "Char: Hi.|Be helpful.|Be helpful.|Stay in character.|Stay in character.",
            ),
        ),
        (
            concat!(
                "{{lastMessage}}|{{last_message}}|{{lastUserMessage}}|",
                "{{last_user_message}}|{{lastCharMessage}}|{{last_char_message}}|",
                "{{messageCount}}|{{message_count}}|{{chatId}}|{{chat_id}}",
            ),
            "last|last|from-user|from-user|from-char|from-char|3|3|chat-1|chat-1",
        ),
        ("a{{newline}}b{{nl}}c x{{trim}}y{{noop}}z", "a\nb\nc xyz"),
        (
            "{{original}}|{{input}}|{{idle_duration}}",
            "ORIGINAL|hello there|42",
        ),
        ("{{{user}}} {{user}}", "{Alice} Alice"),
        (
            "{{totally_unknown}} {{tools}} {{ user }} {{",
            "{{totally_unknown}} {{tools}} {{ user }} {{",
        ),
    ] {
        assert_eq!(state.expand(text, &ctx).unwrap(), expected, "{text}");
    }
    assert_eq!(state.variable_writes(), 0);
    assert_eq!(state.draws_consumed(), 0);
}

#[test]
fn assistant_defaults_and_missing_values() {
    assert_eq!(
        render(
            "{{user}}|{{char}}|{{description}}|{{lastMessage}}|{{messageCount}}|{{idle_duration}}|{{time}}"
        ),
        "User|Assistant|||0|0|"
    );
    assert_eq!(
        render("{{getvar::missing}}|{{getglobalvar::missing}}|{{addvar::missing::}}"),
        "||{{addvar::missing::}}"
    );
}

#[test]
fn malformed_macro_spelling_does_not_execute_or_require_draws() {
    let text = concat!(
        "{{pick::a}b}}|{{if::true::a}b}}|{{setvar::x::a}b}}|",
        "{{getvar::x}bad}}|{{random::18446744073709551616::bad}}|",
        "{{roll::18446744073709551616dbad}}",
    );
    assert_eq!(render(text), text);
}

#[test]
fn clock_values_are_exact_host_projections_and_can_round_trip() {
    let env: TemplateEnvironment = serde_json::from_value(json!({
        "time": {
            "time": "08:34", "time_12h": "\u{4e0a}\u{5348} 08:34",
            "date": "2025-01-02", "date_local": "2025\u{5e74}1\u{6708}2\u{65e5}",
            "weekday": "\u{661f}\u{671f}\u{56db}", "day": "2", "month": "\u{4e00}\u{6708}",
            "year": "2025", "datetime": "2025-01-02 08:34:56",
            "iso_date": "2025-01-02T08:34:56.123+08:00"
        }
    }))
    .unwrap();
    assert_eq!(
        serde_json::from_str::<TemplateEnvironment>(&serde_json::to_string(&env).unwrap()).unwrap(),
        env
    );
    let template = concat!(
        "{{time}}|{{time_12h}}|{{date}}|{{date_local}}|{{weekday}}|",
        "{{day}}|{{month}}|{{year}}|{{datetime}}|{{iso_date}}|{{TIME}}",
    );
    let ctx: TemplateContext = serde_json::from_value(json!({ "idle_duration": -1 })).unwrap();
    assert_eq!(ctx.character_name, "Assistant");
    let mut state = TemplateState::new(&env).unwrap();
    assert_eq!(
        state.expand(template, &ctx).unwrap(),
        concat!(
            "08:34|\u{4e0a}\u{5348} 08:34|2025-01-02|2025\u{5e74}1\u{6708}2\u{65e5}|",
            "\u{661f}\u{671f}\u{56db}|2|\u{4e00}\u{6708}|2025|2025-01-02 08:34:56|",
            "2025-01-02T08:34:56.123+08:00|08:34",
        ),
    );
    assert_eq!(state.expand("{{idle_duration}}", &ctx).unwrap(), "-1");
}

#[test]
fn conditionals_pin_legacy_truthiness_and_then_tail() {
    for (text, expected) in [
        ("{{if::yes::THEN}}", "THEN"),
        ("{{if::::THEN}}", ""),
        ("{{if::0::THEN}}", ""),
        ("{{if::FaLsE::THEN}}", ""),
        ("{{if::0::THEN::ELSE}}", ""),
        ("{{if::a==a::EQ::NE}}", "EQ::NE"),
        ("{{if::!0::T::F}}", "T::F"),
        ("{{if::a==b::EQ::NE}}", ""),
        ("{{if::  a != b  :: T }}", " T "),
        ("{{if::!!0::T}}", ""),
        ("{{if::a==a==b::T}}", "T"),
        ("{{if::true::{{user}}}}", "User"),
        (
            "{{if::false::{{incvar::not_written}}}}{{getvar::not_written}}",
            "",
        ),
    ] {
        assert_eq!(render(text), expected, "{text}");
    }
}

#[test]
fn fixed_draw_order_across_families_and_units() {
    let mut draws = vec![100, 0, 4, 0, 5, 19, 1];
    // UUID has 30 random normal nibbles and one variant nibble.
    draws.extend([0; 31]);
    draws.push(71);
    let env = with_draws(draws);
    let mut state = TemplateState::new(&env).unwrap();
    let ctx = TemplateContext::default();
    assert_eq!(
        state
            .expand(
                concat!(
                    "{{uuid}}|{{pick::a::b::c}}|{{roll::2D6}}|{{roll::d20}}|",
                    "{{random::5::9}}|{{random}}|{{random}}",
                ),
                &ctx
            )
            .unwrap(),
        "00000000-0000-4000-8000-000000000000|b|7|20|9|100|0"
    );
    assert_eq!(state.draws_consumed(), 38);
    assert_eq!(state.expand("{{random}}", &ctx).unwrap(), "71");
    assert_eq!(state.draws_consumed(), 39);
    assert_eq!(
        state
            .expand(
                "{{random::9::9}} {{random::9::3}} {{roll::0d20}} {{roll::4d0}}",
                &ctx
            )
            .unwrap(),
        "9 9 0 0"
    );
    assert_eq!(state.draws_consumed(), 39);
}

#[test]
fn seeded_draws_are_reproducible_and_explicitly_exclusive() {
    let ctx = TemplateContext::default();
    let env: TemplateEnvironment = serde_json::from_value(json!({ "random_seed": 0 })).unwrap();
    let mut first = TemplateState::new(&env).unwrap();
    let mut second = TemplateState::new(&env).unwrap();
    assert_eq!(
        first.expand("{{random}}{{setvar:: ::oops}}", &ctx),
        Err(Error::InvalidInput("empty template variable name"))
    );
    assert_eq!(first.draws_consumed(), 0);
    for text in [
        "{{roll::d6}}/{{random::5::9}}",
        "{{uuid}}/{{pick::X::Y}}/{{random}}",
    ] {
        assert_eq!(first.expand(text, &ctx), second.expand(text, &ctx));
    }
    assert_eq!(first.draws_consumed(), 35);
    assert_eq!(second.draws_consumed(), 35);
    let conflict = TemplateEnvironment {
        random_draws: vec![0],
        ..env
    };
    assert!(matches!(
        TemplateState::new(&conflict),
        Err(Error::InvalidInput("conflicting template random sources"))
    ));
}

#[test]
fn random_can_supply_a_conditional_argument_and_pick_an_empty_option() {
    let env = with_draws(vec![0, 101 - 1, 1]);
    let mut state = TemplateState::new(&env).unwrap();
    let ctx = TemplateContext::default();
    let output = state
        .expand(
            "{{if::{{random}}::no}}|{{if::{{random}}::{{user}}}}|{{pick::a::::c}}",
            &ctx,
        )
        .unwrap();
    assert_eq!(output, "|User|");
}

#[test]
fn fixed_variable_pass_order_and_dart_vm_numeric_rendering() {
    let env = TemplateEnvironment {
        variables: TemplateVariables {
            global: BTreeMap::from([("g".into(), json!(7))]),
            local: BTreeMap::from([("a".into(), json!(1))]),
        },
        ..TemplateEnvironment::default()
    };
    let mut state = TemplateState::new(&env).unwrap();
    let ctx = TemplateContext::default();
    assert_eq!(
        state
            .expand(
                "g={{GETVAR::a}} inc={{incvar::a}} dec={{decvar::a}} add={{addvar::a::5}}",
                &ctx
            )
            .unwrap(),
        "g=6.0 inc=7.0 dec=6.0 add="
    );
    assert_eq!(
        state.expand("inc={{incglobalvar::g}} dec={{decglobalvar::g}} add={{addglobalvar::g::3}} v=[{{getglobalvar::g}}]", &ctx).unwrap(),
        "inc=11.0 dec=10.0 add= v=[10.0]"
    );
    assert_eq!(
        state
            .expand(
                concat!(
                    "[{{setvar:: greet ::hi}}][{{getvar::greet}}]",
                    "[{{getglobalvar::name}}][{{setglobalvar::name::Alice}}]",
                    "{{setvar::value:: 0042.0 }}{{getvar::value}}"
                ),
                &ctx
            )
            .unwrap(),
        "[][hi][Alice][]42"
    );
    assert_eq!(state.variable_writes(), 9);
}

#[test]
fn scratch_scopes_mirror_initial_globals_but_never_write_through() {
    let env = TemplateEnvironment {
        variables: TemplateVariables {
            global: BTreeMap::from([
                ("count".into(), json!(1)),
                ("items".into(), json!(["initial"])),
            ]),
            local: BTreeMap::from([("count".into(), json!(8))]),
        },
        ..TemplateEnvironment::default()
    };
    let initial = env.clone();
    let mut state = TemplateState::new(&env).unwrap();
    let ctx = TemplateContext::default();
    for (text, expected) in [
        (
            "{{incvar::count}}/{{getvar::count}}/{{getglobalvar::count}}",
            "9/9/1",
        ),
        (
            "{{addglobalvar::items::next}}{{getglobalvar::items}}",
            "[\"initial\",\"next\"]",
        ),
        ("{{getvar::items}}", "[initial]"),
        ("{{setvar::name::Aria}}{{getvar::name}}", "Aria"),
        ("{{setglobalvar::new::g}}{{getvar::new}}", ""),
        ("{{getglobalvar::new}}", "g"),
        (
            "{{setvar::text::hello}}{{addvar::text::!}}{{getvar::text}}",
            "hello!",
        ),
        (
            "{{incvar::items}}|{{getvar::items}}",
            "[initial, 1]|[\"initial\",1]",
        ),
        (
            "{{incvar::missing}}|{{getvar::missing}}|{{getvar::name}}",
            "1|1|Aria",
        ),
    ] {
        assert_eq!(state.expand(text, &ctx).unwrap(), expected, "{text}");
    }
    assert_eq!(env, initial);
    let mut next_turn = TemplateState::new(&env).unwrap();
    assert_eq!(
        next_turn
            .expand(
                "{{getvar::count}}/{{getglobalvar::items}}/{{getvar::name}}",
                &ctx
            )
            .unwrap(),
        "8/[initial]/"
    );
}

#[test]
fn variable_array_concat_and_absent_or_null_values() {
    let env = TemplateEnvironment {
        variables: TemplateVariables {
            local: BTreeMap::from([
                ("list".into(), json!("[1,2]")),
                ("null".into(), Value::Null),
                ("text".into(), json!("[not valid JSON")),
            ]),
            ..TemplateVariables::default()
        },
        ..TemplateEnvironment::default()
    };
    let mut state = TemplateState::new(&env).unwrap();
    assert_eq!(
        state
            .expand(
                concat!(
                    "{{addvar::list::3}}{{getvar::list}}|{{getvar::null}}|",
                    "{{addvar::text::!}}{{getvar::text}}|{{decvar::missing}}|",
                    "{{setvar::empty::}}{{getvar::empty}}",
                ),
                &TemplateContext::default()
            )
            .unwrap(),
        "[1,2,\"3\"]||[not valid JSON!|-1|"
    );
}

#[test]
fn pasted_string_delimiters_remain_literal_after_substitution_and_variable_read() {
    let env = TemplateEnvironment {
        time: TemplateTime {
            time: "08:34".into(),
            ..TemplateTime::default()
        },
        variables: TemplateVariables {
            local: BTreeMap::from([("stored".into(), json!("{{setglobalvar::injected::yes}}"))]),
            ..TemplateVariables::default()
        },
        ..TemplateEnvironment::default()
    };
    let ctx = TemplateContext {
        user_name: "{{persona}}".into(),
        character_name: "{{user}}".into(),
        current_input: "{{time}} :: }} {{incvar::score}} 😃".into(),
        last_message: "{{input}}".into(),
        last_user_message: "{{nl}}".into(),
        last_character_message: "{{last_message}}".into(),
        original_prompt: "{{getvar::score}}".into(),
        ..TemplateContext::default()
    };
    let mut state = TemplateState::new(&env).unwrap();
    assert_eq!(
        state
            .expand(
                concat!(
                    "{{char}}|{{user}}|{{lastMessage}}|{{lastUserMessage}}|",
                    "{{lastCharMessage}}|{{original}}|{{input}}|{{getvar::stored}}|",
                    "{{setvar::stored_input::{{input}}}}{{getvar::stored_input}}",
                ),
                &ctx
            )
            .unwrap(),
        concat!(
            "{{user}}|{{persona}}|{{input}}|{{nl}}|{{last_message}}|{{getvar::score}}|",
            "{{time}} :: }} {{incvar::score}} 😃|{{setglobalvar::injected::yes}}|",
            "{{time}} :: }} {{incvar::score}} 😃",
        )
    );
    assert_eq!(state.variable_writes(), 1);
    assert_eq!(
        state
            .expand("{{getvar::score}}/{{getglobalvar::injected}}", &ctx)
            .unwrap(),
        "/"
    );
    assert_eq!(ctx.current_input, "{{time}} :: }} {{incvar::score}} 😃");
}

#[test]
fn authored_fields_can_use_later_passes_and_frozen_units_do_not_replay() {
    let env = TemplateEnvironment {
        variables: TemplateVariables {
            global: BTreeMap::from([("n".into(), json!(0))]),
            ..TemplateVariables::default()
        },
        ..TemplateEnvironment::default()
    };
    let ctx = TemplateContext {
        character_name: "Alice".into(),
        character_description: "{{user}} reads {{personality}}".into(),
        character_personality: "calm".into(),
        ..TemplateContext::default()
    };
    let mut state = TemplateState::new(&env).unwrap();
    assert_eq!(
        state.expand("{{description}}", &ctx).unwrap(),
        "User reads calm"
    );
    let frozen = state
        .expand("Example dialogue:\n{{char}}: {{incvar::n}}", &ctx)
        .unwrap();
    assert_eq!([&frozen, &frozen], ["Example dialogue:\nAlice: 1"; 2]);
    let empty = state.expand("{{addvar::n::1}}", &ctx).unwrap();
    assert_eq!([&empty, &empty], [""; 2]);
    assert_eq!(state.expand("{{getvar::n}}", &ctx).unwrap(), "2.0");
    assert_eq!(state.variable_writes(), 2);
}

#[test]
fn failed_expansion_does_not_consume_draws_or_commit_scratch_writes() {
    let env = with_draws(vec![7]);
    let mut state = TemplateState::new(&env).unwrap();
    let ctx = TemplateContext::default();
    assert_eq!(
        state.expand("{{random}}{{random}}", &ctx),
        Err(Error::InvalidInput("template random tape exhausted"))
    );
    assert_eq!(
        state.expand("{{roll::d6}}", &ctx),
        Err(Error::InvalidInput("template random draw out of range"))
    );
    assert_eq!(
        state.expand(
            "{{random}}{{setvar::okay::v}}{{setglobalvar:: ::oops}}",
            &ctx
        ),
        Err(Error::InvalidInput("empty template variable name"))
    );
    assert_eq!(state.draws_consumed(), 0);
    assert_eq!(state.variable_writes(), 0);
    assert_eq!(
        state.expand("{{getvar::okay}}/{{random}}", &ctx).unwrap(),
        "/7"
    );
}

#[test]
fn resource_bounds_are_explicit() {
    assert!(matches!(
        TemplateState::new(&with_draws(vec![0; 65_537])),
        Err(Error::Limit("template random tape"))
    ));
    let env = with_draws(vec![0]);
    let mut state = TemplateState::new(&env).unwrap();
    let mut ctx = TemplateContext::default();
    for (text, reason) in [
        ("{{roll::4097d6}}".into(), "template dice count"),
        ("{{roll::d4294967297}}".into(), "template random bound"),
        (
            "{{random::4::18446744073709551616}}".into(),
            "template numeric argument",
        ),
        ("{{noop}}".repeat(16_385), "template macro count"),
        (
            format!("{}{}", "{{if::1::".repeat(65), "}}".repeat(65)),
            "template macro nesting",
        ),
        ("a".repeat(1024 * 1024 + 1), "template input bytes"),
        (
            format!("{{{{setvar::n::{}}}}}", "x".repeat(128 * 1024 + 1)),
            "template variable value",
        ),
    ] {
        assert_eq!(state.expand(&text, &ctx), Err(Error::Limit(reason)));
    }
    ctx.current_input = "x".repeat(1024 * 1024 + 1);
    assert_eq!(
        state.expand("{{input}}{{input}}", &ctx),
        Err(Error::Limit("template output bytes"))
    );
    let env = TemplateEnvironment {
        variables: TemplateVariables {
            local: (0..1025)
                .map(|index| (index.to_string(), Value::Null))
                .collect(),
            ..TemplateVariables::default()
        },
        ..TemplateEnvironment::default()
    };
    assert!(matches!(
        TemplateState::new(&env),
        Err(Error::Limit("template scratch variables"))
    ));
}
