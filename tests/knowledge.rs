use std::collections::BTreeSet;

use starry_prompt_compiler::knowledge::{
    CharacterFilter, KnowledgeBook, KnowledgeContext, KnowledgeEntry, KnowledgeInput,
    KnowledgeMatch, LoreAccess, LoreEligibility, MatchReason, ProjectionIdentity, RecallOptions,
    ScanSource, SelectiveLogic, match_knowledge,
};
use starry_prompt_compiler::{Error, KnowledgeOutput, Placement, Role, Tier};

fn entry(id: &str, keys: &[&str], text: &str) -> KnowledgeEntry {
    KnowledgeEntry {
        id: id.into(),
        keys: keys.iter().map(|key| (*key).into()).collect(),
        text: text.into(),
        ..Default::default()
    }
}

fn book(id: &str, entries: Vec<KnowledgeEntry>) -> KnowledgeBook {
    KnowledgeBook {
        id: id.into(),
        revision: "fixed-revision".into(),
        entries,
        ..Default::default()
    }
}

fn input(probe: &str, entries: Vec<KnowledgeEntry>) -> KnowledgeInput {
    KnowledgeInput {
        books: vec![book("book", entries)],
        context: KnowledgeContext {
            current_input: Some(probe.into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn no_recall(input: &mut KnowledgeInput) {
    input.recall.max_candidates = 0;
}

fn run(input: &KnowledgeInput) -> Vec<KnowledgeMatch> {
    match_knowledge(input, || panic!("fixture should not draw a roll")).unwrap()
}

fn ids(matches: &[KnowledgeMatch]) -> Vec<&str> {
    matches.iter().map(|hit| hit.entry_id.as_str()).collect()
}

fn recall_ids(matches: &[KnowledgeMatch]) -> Vec<String> {
    matches
        .iter()
        .filter(|hit| hit.reason == MatchReason::Lexical)
        .map(|hit| format!("{}:{}", hit.book_id, hit.entry_id))
        .collect()
}

#[test]
fn literal_keywords_constant_metadata_and_insertion_order() {
    let mut first = entry("first", &[" ", " DrAgOn ", "missing"], "");
    first.insertion_order = -2;
    let mut sensitive = entry("sensitive", &["DRAGON"], "");
    sensitive.case_sensitive = true;
    let mut whole = entry("whole", &["dragon"], "");
    whole.match_whole_words = true;
    let mut disabled = entry("disabled", &["dragon"], "");
    disabled.enabled = false;
    let mut constant = entry("constant", &["unrelated"], "");
    constant.constant = true;
    constant.insertion_order = 5;
    let mut last_primary = entry("multiple", &["fly", "dragon"], "");
    last_primary.insertion_order = 1;
    let mut request = input(
        "dragonfly",
        vec![
            last_primary,
            whole,
            entry("keyless", &[], ""),
            sensitive,
            first,
            disabled,
            constant,
            entry("blank-key", &[" \n"], ""),
        ],
    );
    no_recall(&mut request);
    let hits = run(&request);
    assert_eq!(ids(&hits), ["first", "keyless", "multiple", "constant"]);
    assert_eq!(hits[0].matched_key.as_deref(), Some(" DrAgOn "));
    assert_eq!(hits[2].matched_key.as_deref(), Some("fly"));
    assert_eq!(hits[0].reason, MatchReason::Keyword);
    assert_eq!(hits[0].book_revision, "fixed-revision");
    for hit in [&hits[1], &hits[3]] {
        assert_eq!(hit.reason, MatchReason::Constant);
        assert_eq!(hit.matched_key, None);
        assert_eq!(hit.score, None);
    }
}

#[test]
fn selective_logic_truth_table() {
    let probes = ["main", "main alpha", "main beta", "main alpha beta"];
    for (logic, expected) in [
        (Some(SelectiveLogic::AndAny), [false, true, true, true]),
        (Some(SelectiveLogic::NotAll), [true, true, true, false]),
        (Some(SelectiveLogic::NotAny), [true, false, false, false]),
        (Some(SelectiveLogic::AndAll), [false, false, false, true]),
        (None, [true; 4]),
    ] {
        let mut rule = entry("item", &["main"], "");
        rule.selective = logic;
        rule.secondary_keys = vec![" alpha ".into(), "beta".into(), "  ".into()];
        for (probe, expected) in probes.into_iter().zip(expected) {
            let mut request = input(probe, vec![rule.clone()]);
            no_recall(&mut request);
            assert_eq!(!run(&request).is_empty(), expected, "{logic:?}, {probe}");
        }
        rule.secondary_keys = vec!["  ".into()];
        let mut request = input("main", vec![rule]);
        no_recall(&mut request);
        assert_eq!(ids(&run(&request)), ["item"]);
    }
}

#[test]
fn unicode_whole_word_and_secondary_boundaries() {
    let mut cjk = entry("cjk", &["塔", "科摩斯塔"], "");
    cjk.match_whole_words = true;
    let mut substring = cjk.clone();
    substring.id = "substring".into();
    substring.match_whole_words = false;
    let mut secondary = entry("secondary", &["Scissors"], "");
    secondary.match_whole_words = true;
    secondary.case_sensitive = true;
    secondary.selective = Some(SelectiveLogic::AndAll);
    secondary.secondary_keys = vec!["塔".into(), "Guard".into()];
    let mut request = input("塔罗牌 科摩斯塔在哪", vec![cjk, substring, secondary]);
    no_recall(&mut request);
    assert_eq!(ids(&run(&request)), ["substring"]);
    request.context.current_input = Some("【塔】 科摩斯塔。 Scissors Guard".into());
    assert_eq!(ids(&run(&request)), ["cjk", "substring", "secondary"]);
    request.context.current_input = Some("Scissors guard 塔".into());
    assert_eq!(ids(&run(&request)), ["cjk", "substring"]);
    request.context.current_input = Some("Scissors Guard 塔罗牌".into());
    assert_eq!(ids(&run(&request)), ["substring"]);
    request.context.current_input = Some("Scissors Guardhouse 塔".into());
    assert_eq!(ids(&run(&request)), ["cjk", "substring"]);
}

#[test]
fn explicit_regex_flags_share_engine_and_invalid_pattern_is_visible_only_when_eligible() {
    let mut regex = entry("regex", &[" /(?<=prefix )([a-z]+) \\1$/i "], "");
    regex.case_sensitive = true;
    regex.selective = Some(SelectiveLogic::AndAny);
    regex.secondary_keys = vec!["/^PREFIX/".into()];
    let slash_literal = entry("literal", &["/guide"], "");
    let mut request = input("PREFIX ECHO echo", vec![regex, slash_literal]);
    assert_eq!(ids(&run(&request)), ["regex"]);
    assert_eq!(
        run(&request)[0].matched_key.as_deref(),
        Some(" /(?<=prefix )([a-z]+) \\1$/i ")
    );
    request.context.current_input = Some("prefix ECHO echo /guide".into());
    assert_eq!(ids(&run(&request)), ["literal"]);

    let mut bad = entry("hidden", &["/[/"], "unused private text");
    bad.eligibility = Some(LoreEligibility {
        required_conditions: vec!["verified".into()],
        ..Default::default()
    });
    request.books[0].entries.push(bad);
    assert_eq!(ids(&run(&request)), ["literal"]);
    request.access.unlocked_conditions.insert("verified".into());
    assert!(matches!(
        match_knowledge(&request, || Ok(0)),
        Err(Error::InvalidInput("regex_syntax"))
    ));
}

#[test]
fn character_filter_and_generation_trigger_gate_all_routes() {
    let mut included = entry("included", &["main"], "");
    included.character_filter = CharacterFilter::Include {
        ids: vec!["specific".into()],
        tags: vec!["group".into()],
    };
    included.generation_triggers = vec![" Continue ".into()];
    let mut excluded = entry("excluded-constant", &[], "");
    excluded.character_filter = CharacterFilter::Exclude {
        ids: vec!["speaker".into()],
        tags: vec![],
    };
    let mut gated_recall = entry("gated-recall", &["author father"], "father father");
    gated_recall.generation_triggers = vec!["normal".into()];
    let mut request = input("main father", vec![included, excluded, gated_recall]);
    request.context.speaker_id = Some("speaker".into());
    request.context.generation_trigger = Some(" CONTINUE ".into());
    assert!(run(&request).is_empty());
    request.context.speaker_tags = vec!["group".into()];
    assert_eq!(ids(&run(&request)), ["included"]);
    request.context.generation_trigger = Some("normal".into());
    assert_eq!(ids(&run(&request)), ["gated-recall"]);
    request.context.speaker_id = Some("specific".into());
    request.context.speaker_tags.clear();
    request.context.generation_trigger = None;
    assert_eq!(
        ids(&run(&request)),
        ["included", "gated-recall", "excluded-constant"]
    );
}

#[test]
fn probability_has_explicit_boundaries_and_is_not_retried_in_other_routes() {
    let mut seed = entry("seed", &["alpha"], "beta");
    seed.probability = Some(100);
    let mut chance = entry("chance", &["beta"], "downstream");
    chance.probability = Some(50);
    let mut constant = entry("constant", &[], "never cascades");
    constant.probability = Some(50);
    let mut zero = entry("zero", &["alpha"], "downstream");
    zero.constant = true;
    zero.probability = Some(0);
    let request = input("alpha", vec![seed, chance, zero, constant]);
    let mut values = [50, 49].into_iter();
    let hits = match_knowledge(&request, || Ok(values.next().unwrap())).unwrap();
    assert_eq!(ids(&hits), ["seed", "constant"]);
    assert_eq!(values.next(), None);
    let hits = match_knowledge(&request, || Ok(49)).unwrap();
    assert_eq!(ids(&hits), ["seed", "chance", "constant"]);
    let failed = match_knowledge(&request, || Ok(50)).unwrap();
    assert_eq!(ids(&failed), ["seed"]);
    assert_eq!(
        match_knowledge(&request, || Ok(100)),
        Err(Error::InvalidInput("knowledge_probability_roll"))
    );
    let exhausted = Error::InvalidInput("fixture_no_draw");
    assert_eq!(
        match_knowledge(&request, || Err(exhausted.clone())),
        Err(exhausted)
    );
}

#[test]
fn cross_book_cascade_uses_each_books_depth_and_preserves_entry_identity() {
    let mut request = input("alpha", vec![entry("same", &["alpha"], "beta")]);
    no_recall(&mut request);
    let mut open = book(
        "open",
        vec![
            entry("same", &["beta"], "gamma"),
            entry("too-deep", &["gamma"], "alpha"),
        ],
    );
    open.max_recursion_depth = 1;
    let mut closed = book("closed", vec![entry("closed", &["beta"], "")]);
    closed.recursive_scanning = false;
    let mut zero = book("zero", vec![entry("zero", &["beta"], "")]);
    zero.max_recursion_depth = 0;
    let cycle = book("cycle", vec![entry("cycle", &["gamma"], "alpha")]);
    request.books.extend([open, closed, zero, cycle]);
    let hits = run(&request);
    let sources: Vec<_> = hits
        .iter()
        .map(|hit| (hit.book_id.as_str(), hit.entry_id.as_str()))
        .collect();
    assert_eq!(
        sources,
        [("book", "same"), ("open", "same"), ("cycle", "cycle")]
    );
    request.books[0].allow_entry_cascade = false;
    assert_eq!(ids(&run(&request)), ["same"]);
}

#[test]
fn recursion_exclusion_and_prevention_are_independent() {
    let seed = entry("seed", &["start"], "next");
    let mut excluded = entry("excluded", &["next"], "blocked");
    excluded.exclude_recursion = true;
    let mut stop = entry("stop", &["next"], "stop-text");
    stop.prevent_recursion = true;
    let mut non_history = entry("persona-only", &["next"], "");
    non_history.scan_sources = vec![ScanSource::PersonaDescription];
    let mut request = input(
        "start",
        vec![
            seed,
            excluded,
            stop,
            entry("from-excluded", &["blocked"], ""),
            entry("from-stop", &["stop-text"], ""),
            non_history,
        ],
    );
    no_recall(&mut request);
    assert_eq!(ids(&run(&request)), ["seed", "stop"]);
    request.context.current_input = Some("next".into());
    assert_eq!(ids(&run(&request)), ["excluded", "stop", "from-excluded"]);
    request.books[0].entries[1].prevent_recursion = true;
    assert_eq!(ids(&run(&request)), ["excluded", "stop"]);
}

#[test]
fn delayed_levels_open_on_recursion_and_cannot_outgrow_depth() {
    let mut lowest = entry("lowest", &["alpha"], "");
    lowest.delay_until_recursion = Some(1);
    lowest.prevent_recursion = true;
    let mut high = entry("high", &["alpha"], "");
    high.delay_until_recursion = Some(7);
    high.prevent_recursion = true;
    let mut peer = high.clone();
    peer.id = "peer".into();
    let mut highest = entry("highest", &["alpha"], "");
    highest.delay_until_recursion = Some(90);
    let mut request = input(
        "alpha",
        vec![
            lowest,
            high,
            peer,
            highest,
            entry("seed", &["alpha"], "beta"),
        ],
    );
    no_recall(&mut request);
    request.books[0].max_recursion_depth = 2;
    assert_eq!(ids(&run(&request)), ["seed", "lowest", "high", "peer"]);
    request.books[0].max_recursion_depth = 3;
    assert_eq!(
        ids(&run(&request)),
        ["seed", "lowest", "high", "peer", "highest"]
    );
    request.books[0].entries.truncate(1);
    assert!(run(&request).is_empty());
    request.books[0]
        .entries
        .push(entry("seed", &["alpha"], "beta"));
    assert_eq!(ids(&run(&request)), ["seed", "lowest"]);
    request.books[0].recursive_scanning = false;
    let lowest = &mut request.books[0].entries[0];
    lowest.constant = true;
    lowest.exclude_recursion = true;
    let hits = run(&request);
    assert_eq!(ids(&hits), ["seed", "lowest"]);
    assert_eq!(hits[1].reason, MatchReason::Constant);
}

#[test]
fn authorized_history_suffix_and_scope_are_shared_by_keyword_and_recall() {
    let key = "米雪儿的父亲";
    let mut wide = entry("wide", &[key], "她的父亲失踪了");
    wide.scan_depth = Some(2);
    wide.scan_sources = vec![ScanSource::History];
    let mut persona = entry("persona", &[key], "她的父亲失踪了");
    persona.scan_sources = vec![ScanSource::PersonaDescription];
    persona.scan_depth = Some(0);
    let mut opted_out = entry("opt-out", &[key], "她的父亲失踪了");
    opted_out.scan_sources = vec![ScanSource::Scenario];
    let mut request = input(
        "你好",
        vec![entry("narrow", &[key], ""), wide, persona, opted_out],
    );
    request.books[0].scan_depth = Some(1);
    request.recall.min_score = 0.01;
    request.context.history = vec!["米雪儿的父亲".into(), "你父亲怎么了".into()];
    request.context.default_scan_sources = vec![ScanSource::History];
    request
        .context
        .source_text
        .insert(ScanSource::PersonaDescription, key.into());
    request
        .context
        .source_text
        .insert(ScanSource::CharacterDescription, key.into());
    let hits = run(&request);
    assert_eq!(ids(&hits), ["persona", "wide"]);
    assert_eq!(hits[0].reason, MatchReason::Keyword);
    assert_eq!(hits[1].reason, MatchReason::Lexical);
    request.books[0].scan_depth = Some(0);
    request.books[0].entries[1].scan_depth = None;
    assert_eq!(ids(&run(&request)), ["persona"]);
    request.books[0].entries[1].scan_depth = Some(3);
    let hits = run(&request);
    assert_eq!(ids(&hits), ["wide", "persona"]);
    assert!(hits.iter().all(|hit| hit.reason == MatchReason::Keyword));
}

#[test]
fn required_term_groups_require_one_sentence_in_both_channels() {
    let mut guarded = entry(
        "engineering",
        &["千年的工程部"],
        "千年工程部门承担机械维修。",
    );
    guarded.required_term_groups = vec![
        vec![" 千年 ".into(), "Millennium".into()],
        vec!["工程部".into(), "机械维修".into()],
    ];
    let mut request = input("", vec![guarded]);
    for (probe, expected) in [
        ("千年的工程部负责什么？", Some(MatchReason::Keyword)),
        ("MILLENNIUM 的学校有工程部吗？", Some(MatchReason::Lexical)),
        (
            "千年 問工程部；阿拜多斯的设施呢？",
            Some(MatchReason::Lexical),
        ),
        ("圣三一的工程部负责什么？阿拜多斯的科研设施呢？", None),
        ("千年。圣三一的工程部负责什么？", None),
        ("千年；工程部负责什么？", None),
        ("千年学校\n工程部负责什么？", None),
        ("千年. 工程部", None),
        ("千年", None),
        ("千年的。工程部", None),
    ] {
        request.context.current_input = Some(probe.into());
        let hits = run(&request);
        assert_eq!(hits.first().map(|hit| hit.reason), expected, "{probe}");
        assert_eq!(hits.len(), usize::from(expected.is_some()), "{probe}");
    }
}

fn identity(revision: &str, scope: &str) -> ProjectionIdentity {
    ProjectionIdentity {
        asset_id: "asset".into(),
        revision: revision.into(),
        unit_id: "unit".into(),
        scope: scope.into(),
    }
}

#[test]
fn locked_entries_cannot_seed_keywords_recall_or_leak_through_sibling_input() {
    let eligibility = LoreEligibility {
        required_conditions: vec!["choice".into(), "visit".into()],
        min_stage: "chapter-2".into(),
        speaker_scope: vec!["speaker".into()],
    };
    let mut constant = entry("constant", &[], "constant-secret");
    let mut keyword = entry("keyword", &["alpha"], "guarded-link");
    let mut lexical = entry("lexical", &["米雪儿的父亲"], "lexical-secret");
    for guarded in [&mut constant, &mut keyword, &mut lexical] {
        guarded.eligibility = Some(eligibility.clone());
    }
    let mut request = input(
        "alpha 父亲怎么了",
        vec![
            constant,
            keyword,
            lexical,
            entry("keyword-child", &["guarded-link"], ""),
            entry("lexical-child", &["lexical-secret"], ""),
            entry("constant-child", &["constant-secret"], ""),
        ],
    );
    request.recall.min_score = 0.01;
    request.context.speaker_id = Some("speaker".into());
    request
        .context
        .history
        .push("choice visit chapter-2".into());
    request.access.unlocked_conditions.insert("visit".into());
    let branch = request.clone();
    assert!(run(&branch).is_empty());
    request.access.unlocked_conditions.insert("choice".into());
    assert!(run(&request).is_empty());
    request.access.reached_stages.insert("chapter-2".into());
    request.context.speaker_id = Some("other".into());
    assert!(run(&request).is_empty());
    request.context.speaker_id = Some("speaker".into());
    assert_eq!(
        ids(&run(&request)),
        ["keyword", "keyword-child", "lexical", "constant"]
    );
    assert!(run(&branch).is_empty());
}

#[test]
fn locked_lore_cannot_extend_a_stalled_cascade_by_adding_a_delay_level() {
    let mut visible = entry("visible", &["alpha"], "");
    visible.delay_until_recursion = Some(1);
    let mut hidden = entry("hidden", &["alpha"], "");
    hidden.delay_until_recursion = Some(7);
    hidden.eligibility = Some(LoreEligibility {
        required_conditions: vec!["verified".into()],
        ..Default::default()
    });
    let mut request = input("alpha", vec![visible, hidden]);
    assert!(run(&request).is_empty());
    request.access.unlocked_conditions.insert("verified".into());
    assert_eq!(ids(&run(&request)), ["visible", "hidden"]);
}

#[test]
fn proven_projection_coverage_does_not_consume_quota_or_remove_alternatives() {
    let existing = identity("rev-a", "public");
    let mut skipped = entry("skipped", &["米雪儿的父亲"], "secret trigger");
    skipped.projections = vec![existing.clone()];
    let mut partial = entry("partial", &["alpha"], "");
    partial.projections = vec![existing.clone(), identity("rev-a", "private")];
    let mut alternative = partial.clone();
    alternative.id = "alternative".into();
    let mut revised = entry("different-revision", &["alpha"], "");
    revised.projections = vec![identity("rev-b", "public")];
    let mut request = input(
        "alpha 父亲怎么了",
        vec![
            skipped,
            partial,
            alternative,
            revised,
            entry("unprojected", &["陆亭的父亲"], ""),
            entry("child", &["secret trigger"], ""),
        ],
    );
    request.recall.max_candidates = 1;
    request.recall.min_score = 0.01;
    request.injected_units = BTreeSet::from([existing]);
    assert_eq!(
        ids(&run(&request)),
        [
            "partial",
            "alternative",
            "different-revision",
            "unprojected"
        ]
    );
}

#[test]
fn serde_rejects_invalid_qualification_and_runtime_rejects_bad_identities() {
    for invalid in [
        serde_json::json!(null),
        serde_json::json!([]),
        serde_json::json!({"required_conditions": "clue"}),
        serde_json::json!({"required_conditions": ["clue", "clue"]}),
        serde_json::json!({"min_stage": ""}),
        serde_json::json!({"speaker_scope": [false]}),
        serde_json::json!({"required_condition": "clue"}),
    ] {
        assert!(
            serde_json::from_value::<KnowledgeEntry>(serde_json::json!({
                "id": "guarded",
                "eligibility": invalid
            }))
            .is_err(),
            "{invalid}"
        );
    }
    let request = input("alpha", vec![entry("duplicate", &["alpha"], "body")]);
    let wire = serde_json::to_value(&request).unwrap();
    assert_eq!(
        serde_json::from_value::<KnowledgeInput>(wire).unwrap(),
        request
    );

    let mut duplicate = request;
    let mut item = duplicate.books[0].entries[0].clone();
    item.eligibility = Some(LoreEligibility {
        required_conditions: vec!["unreached".into()],
        ..Default::default()
    });
    // Reject even if the earlier occurrence would be filtered by eligibility.
    duplicate.books[0].entries.insert(0, item);
    assert_eq!(
        match_knowledge(&duplicate, || Ok(0)),
        Err(Error::InvalidInput("knowledge_entry_identity"))
    );
    duplicate.books[0].entries.remove(0);
    duplicate.books[0].entries[0].projections =
        vec![identity("rev-a", "same"), identity("rev-a", "same")];
    assert_eq!(
        match_knowledge(&duplicate, || Ok(0)),
        Err(Error::InvalidInput("knowledge_projection_identity"))
    );
    duplicate.books[0].entries[0].projections.clear();
    duplicate.access = LoreAccess::default();
    duplicate.books[0].entries[0].eligibility = Some(LoreEligibility {
        min_stage: " ".into(),
        ..Default::default()
    });
    assert_eq!(
        match_knowledge(&duplicate, || Ok(0)),
        Err(Error::InvalidInput("knowledge_lore_qualification"))
    );
}

#[test]
fn output_defaults_for_forge_and_round_trips_without_affecting_matching() {
    let json = serde_json::json!({"id": "one", "keys": ["alpha"], "text": "details"});
    let omitted = serde_json::from_value::<KnowledgeEntry>(json).unwrap();
    assert_eq!(omitted.output, KnowledgeOutput::default());
    let mut custom = omitted.clone();
    custom.output = KnowledgeOutput {
        role: Role::User,
        placement: Placement::Depth { depth: 2 },
        tier: Tier::High,
        priority: 7,
        exempt: true,
    };
    assert_eq!(
        serde_json::from_value::<KnowledgeEntry>(serde_json::to_value(&custom).unwrap()).unwrap(),
        custom
    );
    assert_eq!(
        run(&input("alpha", vec![custom])),
        run(&input("alpha", vec![omitted]))
    );
}

#[test]
fn a_book_cannot_have_two_revisions_in_one_match_request() {
    let mut request = input("alpha", vec![entry("one", &["alpha"], "")]);
    let mut wrong_revision = request.books[0].clone();
    wrong_revision.revision = "another-revision".into();
    request.books.push(wrong_revision);
    assert_eq!(
        match_knowledge(&request, || Ok(0)),
        Err(Error::InvalidInput("knowledge_book_identity"))
    );
}

#[test]
fn bm25_statistics_span_all_eligible_documents_and_use_utf16_lengths() {
    let mut request = input(
        "父亲 父亲",
        vec![
            entry("target", &["藏家父亲"], "父亲"),
            entry("screened-out", &["远岸"], "😀"),
        ],
    );
    let hits = run(&request);
    assert_eq!(ids(&hits), ["target"]);
    assert_eq!(hits[0].matched_key.as_deref(), Some("藏家父亲"));
    assert_eq!(hits[0].reason, MatchReason::Lexical);
    // Eligible raw lengths: 8 and 6 (emoji is two UTF-16 units). There is
    // one unique query bigram, document frequency 1 and term frequency 2.
    let expected = 2.0_f64.ln() * (4.4 / (2.0 + 1.2 * (0.25 + 0.75 * 8.0 / 7.0)));
    assert!((hits[0].score.unwrap() - expected).abs() < 1e-12);
    request.recall.require_key_overlap = false;
    assert_eq!(run(&request), hits);
    request.recall.min_score = expected;
    assert_eq!(ids(&run(&request)), ["target"]);
    request.recall.min_score = expected + 1e-10;
    assert!(run(&request).is_empty());
    request.recall.min_score = 0.0;
    request.books[0].entries.pop();
    assert!(run(&request)[0].score.unwrap() < expected);
}

#[test]
fn bm25_ranks_frequency_length_ties_best_key_and_cap() {
    let mut low_order = entry("first-in-execution", &["藏家父亲"], "父亲");
    low_order.insertion_order = -5;
    let repeated = entry("repeated", &["藏家父亲", "客人父亲"], "父亲父亲");
    let identical = entry("identical", &["藏家父亲", "客人父亲"], "父亲父亲");
    let long = entry(
        "long",
        &["藏家父亲"],
        &format!("父亲{}", "很远的地方".repeat(40)),
    );
    let mut request = input("你父亲怎么了", vec![long, repeated, low_order, identical]);
    request.recall.min_score = 0.0;
    request.recall.max_candidates = 4;
    let hits = run(&request);
    assert_eq!(
        ids(&hits),
        ["first-in-execution", "identical", "repeated", "long"]
    );
    assert!(hits[1].score > hits[0].score);
    assert_eq!(hits[1].score, hits[2].score);
    assert!(hits[0].score > hits[3].score);
    assert_eq!(hits[1].matched_key.as_deref(), Some("藏家父亲"));
    request.recall.max_candidates = 1;
    assert_eq!(ids(&run(&request)), ["identical"]);
    request.recall.max_candidates = 0;
    assert!(run(&request).is_empty());
}

#[test]
fn mixed_script_and_symbol_boundaries_make_repeatable_lexical_tokens() {
    let mut request = input(
        "😀你父亲？P.U.S. 42",
        vec![
            entry("mixed", &["P.U.S. 42 藏家父亲"], ""),
            entry("ascii-subword", &["PUSH 142"], ""),
            entry("single", &["塔/Scala"], ""),
            entry("supplementary", &["玄𠀀石"], ""),
        ],
    );
    request.recall.min_score = 0.0;
    let hits = run(&request);
    assert_eq!(ids(&hits), ["mixed"]);
    assert_eq!(hits[0].reason, MatchReason::Lexical);
    assert_eq!(run(&request), hits);
    request.context.current_input = Some("塔？！".into());
    assert_eq!(ids(&run(&request)), ["single"]);
    request.context.current_input = Some("𠀀".into());
    assert_eq!(ids(&run(&request)), ["supplementary"]);
    request.context.current_input = Some("🚀？！".into());
    assert!(run(&request).is_empty());
    request.books.clear();
    assert!(run(&request).is_empty());
}

#[test]
fn lexical_obeys_selective_delay_and_probability_and_never_feeds_cascade() {
    let mut allowed = entry("allowed", &["米雪儿的父亲"], "父亲 secret-link");
    allowed.selective = Some(SelectiveLogic::AndAll);
    allowed.secondary_keys = vec!["proof".into(), "receipt".into()];
    allowed.exclude_recursion = true;
    allowed.prevent_recursion = true;
    let mut vetoed = allowed.clone();
    vetoed.id = "vetoed".into();
    vetoed.selective = Some(SelectiveLogic::NotAny);
    let mut delayed = allowed.clone();
    delayed.id = "delayed".into();
    delayed.delay_until_recursion = Some(3);
    let mut disabled = allowed.clone();
    disabled.id = "disabled".into();
    disabled.enabled = false;
    let mut zero = allowed.clone();
    zero.id = "zero".into();
    zero.probability = Some(0);
    let mut excluded = allowed.clone();
    excluded.id = "excluded".into();
    excluded.character_filter = CharacterFilter::Exclude {
        ids: vec!["speaker".into()],
        tags: vec![],
    };
    let mut request = input(
        "父亲怎么了 proof receipt",
        vec![
            allowed,
            vetoed,
            delayed,
            disabled,
            zero,
            excluded,
            entry("child", &["secret-link"], ""),
        ],
    );
    request.context.speaker_id = Some("speaker".into());
    request.recall.min_score = 0.01;
    assert_eq!(ids(&run(&request)), ["allowed"]);
    request.books[0].entries[0].prevent_recursion = false;
    request.books[0].entries[0].exclude_recursion = false;
    assert_eq!(ids(&run(&request)), ["allowed"]);
    request.books[0].entries[0].probability = Some(1);
    let matching = match_knowledge(&request, || Ok(0)).unwrap();
    assert_eq!(ids(&matching), ["allowed"]);
    let rejected = match_knowledge(&request, || Ok(1)).unwrap();
    assert!(rejected.is_empty());
}

type AtlasEntry = (&'static [&'static str], i64, bool, &'static str);

fn atlas_book(id: &str, rows: &[AtlasEntry]) -> KnowledgeBook {
    let entries = rows
        .iter()
        .enumerate()
        .map(|(uid, (keys, order, constant, body))| {
            // The Atlas assets use the first key as the comment and heading.
            let mut entry = entry(&uid.to_string(), keys, &format!("【{}】\n{body}", keys[0]));
            entry.comment = keys[0].into();
            entry.insertion_order = -*order;
            entry.constant = *constant;
            entry
        })
        .collect();
    KnowledgeBook {
        max_recursion_depth: 0,
        ..book(id, entries)
    }
}

fn atlas() -> KnowledgeInput {
    // The complete scoring projection of the three Atlas books in
    // starry_injection_service/test/fixtures, embedded for offline replay.
    let crews = [
        (&["线缆队"][..], 10, false, "线缆队每天点收备用导线。"),
        (&["夜巡队"][..], 20, false, "夜巡队从灯塔步行巡至东堤。"),
        (
            &["记录组"][..],
            30,
            false,
            "记录组把潮表装入不同颜色的纸套。",
        ),
        (
            &["值守员"][..],
            5,
            true,
            "值守员应先交接未核对的读数，再填写当天的出入记录。",
        ),
        (
            &["值班长"][..],
            40,
            false,
            "值班长负责在起雾时暂停堤外巡查。",
        ),
        (
            &["巡堤员"][..],
            50,
            false,
            "巡堤员随身携带一枚有刻度的测绳。",
        ),
        (
            &["叶漫"][..],
            60,
            false,
            "叶漫负责接报和调度，值班时在窗台放一面反光牌。",
        ),
        (
            &["雾号手"][..],
            70,
            false,
            "雾号手会在巡逻艇靠岸前鸣号两次。",
        ),
    ];
    let observatory = [
        (
            &["岚港"][..],
            1,
            true,
            "岚港观测站每天抄录潮表。风切台与潮汐钟的读数由两班值守员交叉核实。",
        ),
        (
            &["折光"][..],
            10,
            false,
            "折光是海雾中出现的彩带。制图员在风切台记录它的方向。",
        ),
        (
            &["雾灯"][..],
            20,
            false,
            "雾灯照亮堤岸的检修梯。连续两次熄灭就应前往潮汐钟确认线路。",
        ),
        (
            &["风切台"][..],
            30,
            false,
            "风切台除校验风速外，也能俯瞰西码头。",
        ),
        (
            &["潮汐钟"][..],
            40,
            false,
            "潮汐钟靠浮筒牵引，每整点留下一格墨迹。",
        ),
        (
            &["逆折光"][..],
            50,
            false,
            "逆折光可能使远处船灯看起来比实际位置更低。",
        ),
        (&["制图员"][..], 60, false, "制图员分开记录目测和仪器数据。"),
        (&["回声井"][..], 70, false, "回声井可测量暗渠的水位。"),
        (
            &["西码头"][..],
            80,
            false,
            "西码头只开放靠岸最内侧的两个泊位。",
        ),
    ];
    let weather = [
        (
            &["蓝雾"][..],
            1,
            false,
            "蓝雾多见于海水退到石阶以下时。若灯光突然染蓝，值守员应抄下风向与潮高，再通知线缆队检查灯罩。",
        ),
        (
            &["试光"][..],
            10,
            false,
            "试光用一块磨砂玻璃校验灯色。先取背风面的读数，再与东堤的基准灯比较。两次差距超过一格就记为待复查。",
        ),
        (
            &["降雨线"][..],
            20,
            false,
            "降雨线用来区分海面阵雨和岸上的雾气。",
        ),
        (
            &["陆亭", "陆叔", "陆离的父亲", "避风棚"][..],
            5,
            false,
            "陆亭上次巡堤时在避风棚歇脚。归队后将潮位手稿转交给记录组，今天由他女儿陆离替班。",
        ),
        (
            &["回港旗"][..],
            30,
            false,
            "回港旗只在雾号和信号灯都不能用时展开。",
        ),
    ];
    KnowledgeInput {
        books: vec![
            atlas_book("atlas-crews", &crews),
            atlas_book("atlas-observatory", &observatory),
            atlas_book("atlas-weather", &weather),
        ],
        ..Default::default()
    }
}

#[test]
fn atlas_calibration_replays_keyword_misses_small_talk_and_score_floor() {
    let mut request = atlas();
    for (probe, target) in [
        ("你父亲怎么了", "atlas-weather:3"),
        ("他的父亲还好吗", "atlas-weather:3"),
        ("线缆是干什么的", "atlas-crews:0"),
        ("夜巡要去哪", "atlas-crews:1"),
        ("谁负责记录", "atlas-crews:2"),
        ("值班怎么安排", "atlas-crews:4"),
        ("巡堤有什么装备", "atlas-crews:5"),
    ] {
        request.context.current_input = Some(probe.into());
        let matches = run(&request);
        assert_eq!(recall_ids(&matches), [target], "{probe}");
        assert_eq!(run(&request), matches);
        no_recall(&mut request);
        assert!(
            !run(&request)
                .iter()
                .any(|hit| format!("{}:{}", hit.book_id, hit.entry_id) == target),
            "{probe}"
        );
        request.recall = RecallOptions::default();
    }
    for probe in ["今天天气不错", "晚饭吃什么", "哈哈哈", "你觉得怎么样"] {
        request.context.current_input = Some(probe.into());
        assert!(recall_ids(&run(&request)).is_empty(), "{probe}");
    }
    request.context.current_input = Some("折光到底是什么原理".into());
    let matches = run(&request);
    let keyword: Vec<_> = matches
        .iter()
        .filter(|hit| hit.book_id == "atlas-observatory" && hit.entry_id == "1")
        .collect();
    assert_eq!(keyword.len(), 1);
    assert_eq!(keyword[0].reason, MatchReason::Keyword);
    assert_eq!(keyword[0].matched_key.as_deref(), Some("折光"));
    assert_eq!(keyword[0].score, None);
    assert_eq!(recall_ids(&matches), ["atlas-observatory:5"]);

    request.context.current_input = Some("两次就能确认吗".into());
    assert!(recall_ids(&run(&request)).is_empty());
    request.recall.require_key_overlap = false;
    assert!(!recall_ids(&run(&request)).is_empty());
    request.recall.min_score = 2.2;
    assert!(!recall_ids(&run(&request)).is_empty());
    request.context.current_input = Some("你父亲怎么了".into());
    assert!(
        !recall_ids(&run(&request))
            .iter()
            .any(|id| id == "atlas-weather:3")
    );
}

#[test]
fn large_scopes_and_aggregate_scope_storage_fail_explicitly() {
    let mut request = input(
        &"x".repeat(512 * 1024 + 1),
        vec![entry("one", &["key"], "")],
    );
    assert_eq!(
        match_knowledge(&request, || Ok(0)),
        Err(Error::Limit("knowledge_scan_scope"))
    );

    request.context.current_input = None;
    request.context.history = vec!["x".repeat(10_000); 45];
    request.books[0].entries = (1..=45)
        .map(|depth| KnowledgeEntry {
            scan_depth: Some(depth),
            ..entry(&depth.to_string(), &["key"], "")
        })
        .collect();
    assert_eq!(
        match_knowledge(&request, || Ok(0)),
        Err(Error::Limit("knowledge_scoped_memory"))
    );
}

#[test]
fn lexical_statistics_above_previous_work_budget_are_allowed() {
    let unique_query = (0..300)
        .map(|index| format!("q{index}"))
        .collect::<Vec<_>>()
        .join(" ");
    let request = input(
        &unique_query,
        vec![entry("one", &["author q0"], &"x".repeat(500_000))],
    );
    match_knowledge(&request, || Ok(0)).expect("旧工作量额度内无法完成的合法召回应通过");
}

#[test]
fn lexical_statistic_scans_share_a_bounded_work_budget() {
    let unique_query = (0..1_200)
        .map(|index| format!("q{index}"))
        .collect::<Vec<_>>()
        .join(" ");
    let request = input(
        &unique_query,
        vec![entry("one", &["author q0"], &"x".repeat(500_000))],
    );
    assert_eq!(
        match_knowledge(&request, || Ok(0)),
        Err(Error::Limit("knowledge_work"))
    );
}
