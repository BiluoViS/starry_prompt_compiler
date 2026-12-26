use starry_prompt_compiler::{
    Error,
    regex::{Placement, Rule, Rules, Substitution, display, matches, preview},
};

fn rule(pattern: &str, replacement: &str) -> Rule {
    Rule {
        pattern: pattern.into(),
        replacement: replacement.into(),
        ..Rule::default()
    }
}

#[test]
fn same_zero_based_utf16_positions_as_starry_editors() {
    let input = "🙂猫猫 cat";
    let result = preview(
        &rule(r"/(?<=🙂)(?<word>猫)\k<word>(?= )/u", "<$<word>:$0>"),
        input,
        None,
        None,
    )
    .unwrap();
    assert_eq!(result.text, "🙂<猫:猫猫> cat");
    assert_eq!(result.matches.len(), 1);
    assert_eq!((result.matches[0].start, result.matches[0].end), (2, 4));
    assert_eq!(
        result.matches[0].groups,
        [Some("猫猫".into()), Some("猫".into())]
    );
    assert!(matches(r"/(?<=🙂)(?<word>猫)\k<word>(?= )/u", input).unwrap());
}

#[test]
fn preserves_asset_flags_group_expansion_and_name_substitution() {
    let cases = [
        (r"/cat/i", "dog", "A Cat and CAT", "A dog and dog"),
        (r"/^a.b$/ms", "X", "head\na\nb\ntrail", "head\nX\ntrail"),
        (r"(\w+) (\w+)", "$2-$1", "north gate", "gate-north"),
        (r"\[.*?\]", "({{MaTcH}})", "a[b]c", "a([b])c"),
        (
            r"(?<name>cat)|(dog)",
            "$<name>/$<missing>/$2",
            "cat dog",
            "cat// //dog",
        ),
        (
            r"^(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)$",
            "$10",
            "abcdefghij",
            "a0",
        ),
        (r"/(?=.)/u", "-", "🙂字", "-🙂-字"),
    ];
    for (pattern, replacement, input, expected) in cases {
        let actual = preview(&rule(pattern, replacement), input, None, None).unwrap();
        assert_eq!(actual.text, expected, "{pattern}");
    }
    let mut scripted = rule(r"({{char}})(--)", "$1 {{UsEr}} {{match}}");
    scripted.substitution = Substitution::Escaped;
    scripted.trim_strings = vec![".".into(), "--".into()];
    assert_eq!(
        preview(&scripted, "A.B-- AXB--", Some("A.B"), Some("Reader"))
            .unwrap()
            .text,
        "AB Reader A.B-- AXB--"
    );
}

#[test]
fn matches_empty_spans_and_surrogates_in_legacy_mode() {
    let result = preview(&rule(r"/(?=.)/", ""), "🙂中", None, None).unwrap();
    assert_eq!(result.text, "🙂中");
    assert_eq!(
        result
            .matches
            .iter()
            .map(|item| (item.start, item.end))
            .collect::<Vec<_>>(),
        [(0, 0), (1, 1), (2, 2)]
    );
}

#[test]
fn invalid_input_and_work_exhaustion_do_not_return_partial_output() {
    assert_eq!(
        preview(&rule("[", "text"), "read", None, None),
        Err(Error::InvalidInput("regex_syntax"))
    );
    let long = format!("{}c", "a".repeat(100));
    assert_eq!(
        preview(&rule(r"^(a+)+\1$", "text"), &long, None, None),
        Err(Error::Limit("regex_work"))
    );
}

#[test]
fn committed_display_uses_profile_order_placement_and_original_slot_depth() {
    let placement = Placement::AiOutput;
    let display_rule = Rule {
        placements: [placement].into(),
        display_only: true,
        order: 1,
        max_depth: Some(0),
        ..rule(r"(?<word>chunk)", "$<word>:{{user}}")
    };
    let rules = Rules {
        enabled: true,
        placements: [placement].into(),
        rules: vec![
            Rule {
                placements: [placement].into(),
                display_only: true,
                order: 2,
                ..rule("chunk:Reader", "")
            },
            Rule {
                placements: [placement].into(),
                prompt_only: true,
                ..rule("chunk", "prompt")
            },
            display_rule,
        ],
    };
    assert_eq!(
        display(&rules, "chunk", "Assistant", "Reader", placement, 0).unwrap(),
        Some(String::new())
    );
    assert_eq!(
        display(&rules, "chunk", "Assistant", "Reader", placement, 1).unwrap(),
        None
    );
    assert_eq!(
        display(
            &rules,
            "chunk",
            "Assistant",
            "Reader",
            Placement::Reasoning,
            0,
        )
        .unwrap(),
        None
    );
}
