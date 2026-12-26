//! Matching over a turn's authorized, fixed-revision knowledge and scan text.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::regex::Engine;
use crate::{Error, KnowledgeOutput};

const MAX_ENTRIES: usize = 16_384;
const MAX_SOURCE_ID_BYTES: usize = 1024;
const MAX_ENTRY_BYTES: usize = 512 * 1024;
const MAX_CORPUS_BYTES: usize = 16 * 1024 * 1024;
const MAX_SCOPE_SOURCES: usize = 64;
const MAX_SCOPE_BYTES: usize = 512 * 1024;
const MAX_SCOPED_MEMORY: usize = 8 * 1024 * 1024;
// 单次召回的累计工作量额度，按扫描等操作计数；不是内存额度或执行时限。
const MATCH_WORK: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KnowledgeInput {
    /// Only books the host has authorized for this operation.
    pub books: Vec<KnowledgeBook>,
    pub context: KnowledgeContext,
    pub access: LoreAccess,
    pub recall: RecallOptions,
    /// Content the caller knows is already injected, not competing candidates.
    pub injected_units: BTreeSet<ProjectionIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeBook {
    pub id: String,
    pub revision: String,
    /// None means no further limit on the supplied history.
    #[serde(default)]
    pub scan_depth: Option<usize>,
    #[serde(default = "yes")]
    pub recursive_scanning: bool,
    #[serde(default = "default_recursion_depth")]
    pub max_recursion_depth: usize,
    #[serde(default = "yes")]
    pub allow_entry_cascade: bool,
    pub entries: Vec<KnowledgeEntry>,
}

impl Default for KnowledgeBook {
    fn default() -> Self {
        Self {
            id: String::new(),
            revision: String::new(),
            scan_depth: None,
            recursive_scanning: true,
            max_recursion_depth: default_recursion_depth(),
            allow_entry_cascade: true,
            entries: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KnowledgeEntry {
    pub id: String,
    pub keys: Vec<String>,
    pub secondary_keys: Vec<String>,
    pub text: String,
    pub comment: String,
    pub enabled: bool,
    pub constant: bool,
    /// None ignores secondary keys. An empty secondary list never vetoes.
    pub selective: Option<SelectiveLogic>,
    pub insertion_order: i64,
    pub case_sensitive: bool,
    pub match_whole_words: bool,
    /// None disables probability; otherwise a percent from 0 through 100.
    pub probability: Option<u32>,
    pub prevent_recursion: bool,
    pub exclude_recursion: bool,
    /// None is undelayed. A delayed entry has a positive authored level.
    pub delay_until_recursion: Option<usize>,
    /// None inherits the book's limit; zero scans no history messages.
    pub scan_depth: Option<usize>,
    pub scan_sources: Vec<ScanSource>,
    pub required_term_groups: Vec<Vec<String>>,
    pub generation_triggers: Vec<String>,
    pub character_filter: CharacterFilter,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_eligibility"
    )]
    pub eligibility: Option<LoreEligibility>,
    pub projections: Vec<ProjectionIdentity>,
    pub output: KnowledgeOutput,
}

impl Default for KnowledgeEntry {
    fn default() -> Self {
        Self {
            id: String::new(),
            keys: Vec::new(),
            secondary_keys: Vec::new(),
            text: String::new(),
            comment: String::new(),
            enabled: true,
            constant: false,
            selective: None,
            insertion_order: 0,
            case_sensitive: false,
            match_whole_words: false,
            probability: None,
            prevent_recursion: false,
            exclude_recursion: false,
            delay_until_recursion: None,
            scan_depth: None,
            scan_sources: Vec::new(),
            required_term_groups: Vec::new(),
            generation_triggers: Vec::new(),
            character_filter: CharacterFilter::default(),
            eligibility: None,
            projections: Vec::new(),
            output: KnowledgeOutput::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectiveLogic {
    #[default]
    AndAny,
    NotAll,
    NotAny,
    AndAll,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum CharacterFilter {
    #[default]
    Any,
    Include {
        #[serde(default)]
        ids: Vec<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    Exclude {
        #[serde(default)]
        ids: Vec<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanSource {
    History,
    PersonaDescription,
    CharacterDescription,
    CharacterPersonality,
    CharacterDepthPrompt,
    Scenario,
    CreatorNotes,
    AuthorNote,
}

const ALL_SCAN_SOURCES: [ScanSource; 8] = [
    ScanSource::History,
    ScanSource::PersonaDescription,
    ScanSource::CharacterDescription,
    ScanSource::CharacterPersonality,
    ScanSource::CharacterDepthPrompt,
    ScanSource::Scenario,
    ScanSource::CreatorNotes,
    ScanSource::AuthorNote,
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KnowledgeContext {
    /// Only the host-projected messages from the current branch, oldest first.
    pub history: Vec<String>,
    /// Not repeated in `history`. Counts as the newest message for scan depth.
    pub current_input: Option<String>,
    /// Entry scopes override this; an empty default scans all supplied sources.
    pub default_scan_sources: Vec<ScanSource>,
    pub source_text: BTreeMap<ScanSource, String>,
    pub speaker_id: Option<String>,
    pub speaker_tags: Vec<String>,
    pub generation_trigger: Option<String>,
}

/// These are facts verified by the host for this operation, not dialogue text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoreAccess {
    pub unlocked_conditions: BTreeSet<String>,
    pub reached_stages: BTreeSet<String>,
}

impl Default for LoreAccess {
    fn default() -> Self {
        Self {
            unlocked_conditions: BTreeSet::new(),
            reached_stages: BTreeSet::from(["default".into()]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoreEligibility {
    pub required_conditions: Vec<String>,
    pub min_stage: String,
    pub speaker_scope: Vec<String>,
}

impl Default for LoreEligibility {
    fn default() -> Self {
        Self {
            required_conditions: Vec::new(),
            min_stage: "default".into(),
            speaker_scope: vec!["*".into()],
        }
    }
}

fn read_eligibility<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LoreEligibility>, D::Error> {
    struct EligibilityMap;

    impl<'de> serde::de::Visitor<'de> for EligibilityMap {
        type Value = Option<LoreEligibility>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a lore qualification object")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
            let eligibility =
                LoreEligibility::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
            if !valid_eligibility(&eligibility) {
                return Err(serde::de::Error::custom("invalid lore qualification"));
            }
            Ok(Some(eligibility))
        }
    }

    deserializer.deserialize_map(EligibilityMap)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectionIdentity {
    pub asset_id: String,
    pub revision: String,
    pub unit_id: String,
    pub scope: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RecallOptions {
    pub min_score: f64,
    pub max_candidates: usize,
    pub require_key_overlap: bool,
}

impl Default for RecallOptions {
    fn default() -> Self {
        Self {
            min_score: 0.3,
            max_candidates: 3,
            require_key_overlap: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    Keyword,
    Constant,
    Lexical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeMatch {
    pub book_id: String,
    pub book_revision: String,
    pub entry_id: String,
    pub reason: MatchReason,
    pub matched_key: Option<String>,
    pub score: Option<f64>,
}

fn yes() -> bool {
    true
}

fn default_recursion_depth() -> usize {
    3
}

fn distinct_nonblank(values: &[String]) -> bool {
    let mut seen = BTreeSet::new();
    values
        .iter()
        .all(|value| !value.trim().is_empty() && seen.insert(value))
}

fn valid_eligibility(eligibility: &LoreEligibility) -> bool {
    !eligibility.min_stage.trim().is_empty()
        && distinct_nonblank(&eligibility.required_conditions)
        && distinct_nonblank(&eligibility.speaker_scope)
}

fn lore_allowed(eligibility: &LoreEligibility, access: &LoreAccess, speaker: Option<&str>) -> bool {
    eligibility
        .speaker_scope
        .iter()
        .any(|allowed| allowed == "*" || speaker == Some(allowed.as_str()))
        && access.reached_stages.contains(&eligibility.min_stage)
        && eligibility
            .required_conditions
            .iter()
            .all(|condition| access.unlocked_conditions.contains(condition))
}

impl KnowledgeEntry {
    fn targets(&self, context: &KnowledgeContext) -> bool {
        let matches_character = |ids: &[String], tags: &[String]| {
            context
                .speaker_id
                .as_ref()
                .is_some_and(|speaker| ids.contains(speaker))
                || tags.iter().any(|tag| context.speaker_tags.contains(tag))
        };
        let character_matches = match &self.character_filter {
            CharacterFilter::Any => true,
            CharacterFilter::Include { ids, tags } => matches_character(ids, tags),
            CharacterFilter::Exclude { ids, tags } => !matches_character(ids, tags),
        };
        character_matches
            && (self.generation_triggers.is_empty()
                || context
                    .generation_trigger
                    .as_deref()
                    .map(str::trim)
                    .filter(|trigger| !trigger.is_empty())
                    .is_none_or(|trigger| {
                        let trigger = trigger.to_lowercase();
                        self.generation_triggers
                            .iter()
                            .any(|item| item.trim().to_lowercase() == trigger)
                    }))
    }

    fn is_constant(&self) -> bool {
        self.constant || self.keys.is_empty()
    }
}

impl KnowledgeContext {
    fn scoped_text(
        &self,
        sources: &[ScanSource],
        depth: Option<usize>,
        work: &mut Work,
    ) -> Result<String, Error> {
        let sources: &[ScanSource] = if !sources.is_empty() {
            sources
        } else if !self.default_scan_sources.is_empty() {
            &self.default_scan_sources
        } else {
            &ALL_SCAN_SOURCES
        };

        let mut result = String::new();
        for source in sources {
            work.spend(1)?;
            if *source == ScanSource::History {
                let messages = self.history.len() + usize::from(self.current_input.is_some());
                let start = messages.saturating_sub(depth.unwrap_or(messages));
                let mut history = String::new();
                for (index, message) in self
                    .history
                    .iter()
                    .chain(self.current_input.iter())
                    .skip(start)
                    .enumerate()
                {
                    push_piece(&mut history, index != 0, message, work)?;
                }
                append_scope(&mut result, &history, work)?;
            } else if let Some(value) = self.source_text.get(source) {
                append_scope(&mut result, value, work)?;
            }
        }
        Ok(result)
    }
}

struct Work(usize);

impl Work {
    fn spend(&mut self, amount: usize) -> Result<(), Error> {
        self.0 = self
            .0
            .checked_sub(amount)
            .ok_or(Error::Limit("knowledge_work"))?;
        Ok(())
    }
}

fn append_scope(result: &mut String, value: &str, work: &mut Work) -> Result<(), Error> {
    work.spend(value.len())?;
    if !value.trim().is_empty() {
        push_piece(result, !result.is_empty(), value, work)?;
    }
    Ok(())
}

fn scope_length(existing: usize, separator: bool, bytes: usize) -> Result<usize, Error> {
    let size = existing
        .saturating_add(usize::from(separator))
        .saturating_add(bytes);
    if size > MAX_SCOPE_BYTES {
        return Err(Error::Limit("knowledge_scan_scope"));
    }
    Ok(size)
}

fn push_piece(
    text: &mut String,
    separator: bool,
    value: &str,
    work: &mut Work,
) -> Result<(), Error> {
    scope_length(text.len(), separator, value.len())?;
    work.spend(value.len())?;
    if separator {
        text.push('\n');
    }
    text.push_str(value);
    Ok(())
}

fn account_scopes(total: &mut usize, size: usize) -> Result<(), Error> {
    *total = total.saturating_add(size);
    if *total > MAX_SCOPED_MEMORY {
        return Err(Error::Limit("knowledge_scoped_memory"));
    }
    Ok(())
}

struct Candidate<'a> {
    book: &'a KnowledgeBook,
    entry: &'a KnowledgeEntry,
    scope: &'a str,
    probability_passed: Option<bool>,
    matched: bool,
}

impl Candidate<'_> {
    fn passes_probability(
        &mut self,
        roll_percent: &mut impl FnMut() -> Result<u32, Error>,
    ) -> Result<bool, Error> {
        match (self.probability_passed, self.entry.probability) {
            (Some(passed), _) => Ok(passed),
            (_, None | Some(100)) => Ok(true),
            (_, Some(chance)) => {
                let roll = roll_percent()?;
                if roll >= 100 {
                    return Err(invalid("knowledge_probability_roll"));
                }
                let passed = roll < chance;
                self.probability_passed = Some(passed);
                Ok(passed)
            }
        }
    }

    fn result(
        &mut self,
        reason: MatchReason,
        key: Option<&str>,
        score: Option<f64>,
    ) -> (i64, KnowledgeMatch) {
        self.matched = true;
        (
            self.entry.insertion_order,
            KnowledgeMatch {
                book_id: self.book.id.clone(),
                book_revision: self.book.revision.clone(),
                entry_id: self.entry.id.clone(),
                reason,
                matched_key: key.map(str::to_owned),
                score,
            },
        )
    }
}

/// Matches explicit inputs with no resource reads, time lookups, or budget
/// admission. Each uncertain entry draws at most once from `roll_percent`
/// (0 through 99). Only eligible hits are returned; no hidden lore is traced.
pub fn match_knowledge(
    input: &KnowledgeInput,
    mut roll_percent: impl FnMut() -> Result<u32, Error>,
) -> Result<Vec<KnowledgeMatch>, Error> {
    let mut regex = Engine::default();
    let mut work = Work(MATCH_WORK);
    let selected = select_entries(input, &mut work)?;
    let mut scopes = BTreeMap::new();
    let mut scope_memory = 0;
    for (book, entry) in &selected {
        let depth = entry.scan_depth.or(book.scan_depth);
        let key = (entry.scan_sources.as_slice(), depth);
        if let std::collections::btree_map::Entry::Vacant(slot) = scopes.entry(key) {
            let scope = input
                .context
                .scoped_text(&entry.scan_sources, depth, &mut work)?;
            account_scopes(&mut scope_memory, scope.len())?;
            slot.insert(scope);
        }
    }
    let mut candidates: Vec<_> = selected
        .into_iter()
        .map(|(book, entry)| Candidate {
            book,
            entry,
            scope: &scopes[&(
                entry.scan_sources.as_slice(),
                entry.scan_depth.or(book.scan_depth),
            )],
            probability_passed: None,
            matched: false,
        })
        .collect();
    let mut matches = Vec::new();

    let depth_limit = candidates
        .iter()
        .filter(|candidate| candidate.book.recursive_scanning)
        .map(|candidate| candidate.book.max_recursion_depth)
        .max()
        .unwrap_or(0);
    let mut delayed: BTreeSet<_> = candidates
        .iter()
        .filter_map(|candidate| candidate.entry.delay_until_recursion)
        .collect();
    let mut open_delay = delayed.pop_first().unwrap_or(0);
    let mut cascade = Vec::new();
    let mut cascade_bytes = 0;

    for depth in 0..=depth_limit {
        let recursing = depth != 0;
        let mut next = Vec::new();
        let mut pass_memory = scope_memory;
        account_scopes(&mut pass_memory, cascade_bytes)?;
        work.spend(cascade_bytes)?;
        let cascade_text = cascade.join("\n");
        let mut combined = BTreeMap::new();
        for candidate in &mut candidates {
            work.spend(1)?;
            let entry = candidate.entry;
            if candidate.matched
                || (recursing
                    && (!candidate.book.recursive_scanning
                        || depth > candidate.book.max_recursion_depth
                        || entry.exclude_recursion))
                || entry
                    .delay_until_recursion
                    .is_some_and(|level| !recursing || level > open_delay)
                || entry.keys.is_empty()
                || !candidate.passes_probability(&mut roll_percent)?
            {
                continue;
            }

            let text = if !cascade.is_empty()
                && (entry.scan_sources.is_empty()
                    || entry.scan_sources.contains(&ScanSource::History))
            {
                match combined.entry(candidate.scope) {
                    std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        let size = scope_length(candidate.scope.len(), true, cascade_bytes)?;
                        account_scopes(&mut pass_memory, size)?;
                        work.spend(size)?;
                        slot.insert(format!("{}\n{cascade_text}", candidate.scope))
                    }
                }
                .as_str()
            } else {
                candidate.scope
            };
            if let Some(key) = matched_primary(entry, text, &mut regex, &mut work)? {
                matches.push(candidate.result(MatchReason::Keyword, Some(key), None));
                if !entry.prevent_recursion && candidate.book.allow_entry_cascade {
                    next.push(entry.text.as_str());
                }
            }
        }

        if next.is_empty() {
            // Only queued levels may extend a stalled cascade. The lowest
            // level was opened before the loop, but never admits a direct hit.
            let Some(level) = delayed.pop_first() else {
                break;
            };
            open_delay = level;
        } else {
            if depth < depth_limit {
                for text in next {
                    cascade_bytes = scope_length(cascade_bytes, !cascade.is_empty(), text.len())?;
                    cascade.push(text);
                }
            }
        }
    }

    matches.extend(recall_matches(
        &mut candidates,
        input.recall,
        &mut roll_percent,
        &mut regex,
        &mut work,
    )?);
    for candidate in &mut candidates {
        if !candidate.matched
            && candidate.entry.is_constant()
            && candidate.passes_probability(&mut roll_percent)?
        {
            matches.push(candidate.result(MatchReason::Constant, None, None));
        }
    }
    matches.sort_by_key(|(order, _)| *order);
    Ok(matches.into_iter().map(|(_, result)| result).collect())
}

fn invalid(code: &'static str) -> Error {
    Error::InvalidInput(code)
}

fn valid_projections(projections: &[ProjectionIdentity]) -> bool {
    let mut seen = BTreeSet::new();
    projections.iter().all(|projection| {
        [
            &projection.asset_id,
            &projection.revision,
            &projection.unit_id,
            &projection.scope,
        ]
        .iter()
        .all(|value| !value.trim().is_empty())
            && seen.insert(projection)
    })
}

// The full compile also validates its source identity map before making
// narrower speaker-specific projections. A hit must join back to exactly one
// source even when eligibility removes a conflicting occurrence.
pub(crate) fn validate_knowledge_sources(books: &[KnowledgeBook]) -> Result<(), Error> {
    if books.len() > MAX_ENTRIES {
        return Err(Error::Limit("knowledge_books"));
    }
    let mut book_ids = BTreeSet::new();
    let mut count = 0usize;
    let valid_id = |id: &str| id.len() <= MAX_SOURCE_ID_BYTES && !id.trim().is_empty();
    for book in books {
        if !valid_id(&book.id) || !valid_id(&book.revision) || !book_ids.insert(&book.id) {
            return Err(invalid("knowledge_book_identity"));
        }
        count = count.saturating_add(book.entries.len());
        if count > MAX_ENTRIES {
            return Err(Error::Limit("knowledge_entries"));
        }
        let mut entry_ids = BTreeSet::new();
        for entry in &book.entries {
            if !valid_id(&entry.id) || !entry_ids.insert(&entry.id) {
                return Err(invalid("knowledge_entry_identity"));
            }
        }
    }
    Ok(())
}

fn select_entries<'a>(
    input: &'a KnowledgeInput,
    work: &mut Work,
) -> Result<Vec<(&'a KnowledgeBook, &'a KnowledgeEntry)>, Error> {
    validate_knowledge_sources(&input.books)?;
    if !input.recall.min_score.is_finite() || input.recall.min_score < 0.0 {
        return Err(invalid("knowledge_recall_threshold"));
    }
    if input.context.source_text.contains_key(&ScanSource::History) {
        return Err(invalid("knowledge_history_source"));
    }
    if input.context.default_scan_sources.len() > MAX_SCOPE_SOURCES {
        return Err(Error::Limit("knowledge_scope_sources"));
    }
    let mut selected = Vec::new();
    let mut corpus_bytes = 0usize;
    for book in &input.books {
        work.spend(1)?;
        for entry in &book.entries {
            work.spend(1)?;
            if let Some(eligibility) = &entry.eligibility {
                if !valid_eligibility(eligibility) {
                    return Err(invalid("knowledge_lore_qualification"));
                }
                if !lore_allowed(
                    eligibility,
                    &input.access,
                    input.context.speaker_id.as_deref(),
                ) {
                    continue;
                }
            }
            if entry.probability.is_some_and(|chance| chance > 100)
                || entry.delay_until_recursion == Some(0)
            {
                return Err(invalid("knowledge_activation_policy"));
            }
            if !valid_projections(&entry.projections) {
                return Err(invalid("knowledge_projection_identity"));
            }
            if !entry.enabled
                || entry.probability == Some(0)
                || !entry.targets(&input.context)
                || (!entry.projections.is_empty()
                    && entry
                        .projections
                        .iter()
                        .all(|projection| input.injected_units.contains(projection)))
            {
                continue;
            }
            if entry.scan_sources.len() > MAX_SCOPE_SOURCES {
                return Err(Error::Limit("knowledge_scope_sources"));
            }
            let scorer_text = entry
                .keys
                .iter()
                .chain(&entry.secondary_keys)
                .chain(entry.required_term_groups.iter().flatten())
                .fold(
                    entry.text.len().saturating_add(entry.comment.len()),
                    |size, text| size.saturating_add(text.len()).saturating_add(1),
                );
            if scorer_text > MAX_ENTRY_BYTES {
                return Err(Error::Limit("knowledge_entry_size"));
            }
            corpus_bytes = corpus_bytes.saturating_add(scorer_text);
            if corpus_bytes > MAX_CORPUS_BYTES {
                return Err(Error::Limit("knowledge_corpus_size"));
            }
            selected.push((book, entry));
        }
    }
    Ok(selected)
}

struct ScanText<'a> {
    raw: &'a str,
    folded: OnceCell<String>,
}

impl<'a> ScanText<'a> {
    fn new(raw: &'a str) -> Self {
        Self {
            raw,
            folded: OnceCell::new(),
        }
    }
}

fn matched_primary<'a>(
    entry: &'a KnowledgeEntry,
    text: &str,
    regex: &mut Engine,
    work: &mut Work,
) -> Result<Option<&'a str>, Error> {
    if !entry.constant && !required_terms_match(entry, text, regex, work)? {
        return Ok(None);
    }
    let text = ScanText::new(text);
    for key in &entry.keys {
        if key_matches(entry, &text, key.trim(), regex, work)? {
            return Ok(if secondary_keys_match(entry, &text, regex, work)? {
                Some(key)
            } else {
                None
            });
        }
    }
    Ok(None)
}

fn is_sentence_break(character: char) -> bool {
    matches!(
        character,
        '\u{3002}'
            | '\u{ff01}'
            | '\u{ff1f}'
            | '!'
            | '?'
            | '\u{ff1b}'
            | ';'
            | '\r'
            | '\n'
            | '\u{2028}'
            | '\u{2029}'
    )
}

fn required_terms_match(
    entry: &KnowledgeEntry,
    text: &str,
    regex: &mut Engine,
    work: &mut Work,
) -> Result<bool, Error> {
    if entry.required_term_groups.is_empty() {
        return Ok(true);
    }
    work.spend(text.len())?;
    let mut sentence_matches = |sentence: &str| -> Result<bool, Error> {
        let sentence = ScanText::new(sentence);
        for terms in &entry.required_term_groups {
            let mut found = false;
            for term in terms {
                if key_matches(entry, &sentence, term.trim(), regex, work)? {
                    found = true;
                    break;
                }
            }
            if !found {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((end, character)) = characters.next() {
        if is_sentence_break(character)
            || (character == '.'
                && characters.peek().is_none_or(|(_, next)| {
                    (*next != '\u{85}' && next.is_whitespace()) || *next == '\u{feff}'
                }))
        {
            if sentence_matches(&text[start..end])? {
                return Ok(true);
            }
            start = end + character.len_utf8();
            if character != '.' {
                while let Some(&(end, next)) = characters.peek() {
                    if !is_sentence_break(next) {
                        break;
                    }
                    characters.next();
                    start = end + next.len_utf8();
                }
            }
        }
    }
    sentence_matches(&text[start..])
}

fn secondary_keys_match(
    entry: &KnowledgeEntry,
    text: &ScanText<'_>,
    regex: &mut Engine,
    work: &mut Work,
) -> Result<bool, Error> {
    let Some(logic) = entry.selective else {
        return Ok(true);
    };
    let mut count = 0;
    let mut matched = 0;
    for key in entry.secondary_keys.iter().map(|key| key.trim()) {
        if !key.is_empty() {
            count += 1;
            matched += usize::from(key_matches(entry, text, key, regex, work)?);
        }
    }
    Ok(count == 0
        || match logic {
            SelectiveLogic::AndAny => matched != 0,
            SelectiveLogic::NotAll => matched != count,
            SelectiveLogic::NotAny => matched == 0,
            SelectiveLogic::AndAll => matched == count,
        })
}

fn is_regex_key(key: &str) -> bool {
    key.strip_prefix('/').is_some_and(|rest| rest.contains('/'))
}

fn key_matches(
    entry: &KnowledgeEntry,
    text: &ScanText<'_>,
    key: &str,
    regex: &mut Engine,
    work: &mut Work,
) -> Result<bool, Error> {
    if key.is_empty() {
        return Ok(false);
    }
    work.spend(text.raw.len().saturating_add(key.len()))?;
    if is_regex_key(key) {
        return regex.matches(key, text.raw);
    }
    let needle;
    let (text, key) = if entry.case_sensitive {
        (text.raw, key)
    } else {
        needle = key.to_lowercase();
        (
            text.folded.get_or_init(|| text.raw.to_lowercase()).as_str(),
            needle.as_str(),
        )
    };
    if !entry.match_whole_words {
        Ok(text.contains(key))
    } else {
        whole_word_match(text, key, work)
    }
}

fn whole_word_match(text: &str, key: &str, work: &mut Work) -> Result<bool, Error> {
    let cjk = key.chars().all(is_cjk_bmp);
    let ascii_word = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let (first, last) = (
        key.chars().next().is_some_and(ascii_word),
        key.chars().next_back().is_some_and(ascii_word),
    );
    let mut from = 0;
    while let Some(index) = text[from..].find(key) {
        let start = from + index;
        let end = start + key.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        let boundary = if cjk {
            !before.is_some_and(is_cjk_bmp) && !after.is_some_and(is_cjk_bmp)
        } else {
            before.is_some_and(ascii_word) != first && after.is_some_and(ascii_word) != last
        };
        if boundary {
            return Ok(true);
        }
        work.spend(key.len())?;
        from = start + key.chars().next().map_or(1, char::len_utf8);
    }
    Ok(false)
}

fn is_cjk_bmp(character: char) -> bool {
    matches!(character as u32, 0x4e00..=0x9fff | 0x3400..=0x4dbf | 0xf900..=0xfaff | 0x3040..=0x30ff)
}

// The reference scores in UTF-16 units. Even supplementary CJK bigrams are
// sliced at those boundaries, so a token may contain an unpaired surrogate.
type Token = Vec<u16>;

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut run = String::new();
    let mut cjk_run = false;
    let flush = |tokens: &mut Vec<Token>, run: &mut String, cjk_run| {
        if run.is_empty() {
            return;
        }
        if cjk_run {
            let units: Vec<_> = run.encode_utf16().collect();
            if units.len() == 1 {
                tokens.push(units);
            } else {
                tokens.extend(units.windows(2).map(<[_]>::to_vec));
            }
        } else {
            tokens.push(run.to_lowercase().encode_utf16().collect());
        }
        run.clear();
    };
    for character in text.chars() {
        let cjk = is_cjk_bmp(character) || matches!(character as u32, 0x20000..=0x2a6df);
        if !cjk && !is_wordish(character) {
            flush(&mut tokens, &mut run, cjk_run);
        } else {
            if cjk_run != cjk {
                flush(&mut tokens, &mut run, cjk_run);
                cjk_run = cjk;
            }
            run.push(character);
        }
    }
    flush(&mut tokens, &mut run, cjk_run);
    tokens
}

fn is_wordish(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || character == '_'
        || matches!(
            character as u32,
            0x00c0..=0x024f | 0x0370..=0x03ff | 0x0400..=0x04ff | 0x0530..=0x058f
                | 0x0590..=0x05ff | 0x0600..=0x06ff | 0x0e00..=0x0e7f | 0x1100..=0x11ff
                | 0xac00..=0xd7af
        )
}

fn literal_key(key: &str) -> bool {
    !is_regex_key(key.trim())
}

struct RecallDocument<'a> {
    candidate_index: usize,
    raw: String,
    length: usize,
    keys: Vec<&'a str>,
}

impl<'a> RecallDocument<'a> {
    fn new(candidate_index: usize, entry: &'a KnowledgeEntry) -> Self {
        let mut raw = String::new();
        let mut keys = Vec::new();
        for key in entry
            .keys
            .iter()
            .chain(&entry.secondary_keys)
            .filter(|key| literal_key(key))
        {
            if !keys.is_empty() {
                raw.push(' ');
            }
            raw.push_str(key);
            keys.push(key.as_str());
        }
        raw.push(' ');
        raw.push_str(&entry.comment);
        raw.push('\n');
        raw.push_str(&entry.text);
        Self {
            candidate_index,
            length: raw.encode_utf16().count(),
            raw,
            keys,
        }
    }

    fn best_key(
        &self,
        query: &BTreeSet<&Token>,
        work: &mut Work,
    ) -> Result<Option<&'a str>, Error> {
        let mut best = None;
        let mut best_overlap = 0;
        for key in &self.keys {
            work.spend(key.len() + 1)?;
            let overlap = tokenize(key)
                .iter()
                .filter(|token| query.contains(token))
                .count();
            if overlap > best_overlap {
                best = Some(*key);
                best_overlap = overlap;
            }
        }
        Ok(best)
    }
}

struct RecallHit<'a> {
    candidate_index: usize,
    score: f64,
    key: Option<&'a str>,
}

fn recall_matches<'a>(
    candidates: &mut [Candidate<'a>],
    options: RecallOptions,
    roll_percent: &mut impl FnMut() -> Result<u32, Error>,
    regex: &mut Engine,
    work: &mut Work,
) -> Result<Vec<(i64, KnowledgeMatch)>, Error> {
    if options.max_candidates == 0 {
        return Ok(Vec::new());
    }
    let mut documents = Vec::new();
    let mut scopes = BTreeMap::<&str, Vec<usize>>::new();
    for (index, candidate) in candidates.iter_mut().enumerate() {
        let entry = candidate.entry;
        if !candidate.matched
            && !entry.is_constant()
            && entry.delay_until_recursion.is_none()
            && entry.keys.iter().any(|key| literal_key(key))
            && candidate.passes_probability(roll_percent)?
        {
            work.spend(candidate.scope.len())?;
            scopes
                .entry(candidate.scope)
                .or_default()
                .push(documents.len());
            documents.push(RecallDocument::new(index, entry));
        }
    }
    let mut hits = Vec::new();
    for (scope, scoped_documents) in scopes {
        rank_scope(
            scope,
            &scoped_documents,
            &documents,
            options,
            &mut hits,
            work,
        )?;
    }
    hits.sort_by(|left, right| {
        let left_candidate = &candidates[left.candidate_index];
        let right_candidate = &candidates[right.candidate_index];
        right.score.total_cmp(&left.score).then_with(|| {
            // The reference breaks equal scores on the UTF-16 runtime ID,
            // qualified by its originating book for cross-book matching.
            runtime_id(left_candidate)
                .cmp(runtime_id(right_candidate))
                .then_with(|| left_candidate.book.id.cmp(&right_candidate.book.id))
                .then_with(|| {
                    left_candidate
                        .book
                        .revision
                        .cmp(&right_candidate.book.revision)
                })
        })
    });

    let mut matches = Vec::new();
    for hit in hits {
        if matches.len() >= options.max_candidates {
            break;
        }
        let candidate = &mut candidates[hit.candidate_index];
        if required_terms_match(candidate.entry, candidate.scope, regex, work)?
            && secondary_keys_match(
                candidate.entry,
                &ScanText::new(candidate.scope),
                regex,
                work,
            )?
        {
            matches.push(candidate.result(MatchReason::Lexical, hit.key, Some(hit.score)));
        }
    }
    Ok(matches)
}

fn runtime_id<'a>(candidate: &'a Candidate<'_>) -> impl Iterator<Item = u16> + 'a {
    candidate
        .book
        .id
        .encode_utf16()
        .chain(std::iter::once(u16::from(b':')))
        .chain(candidate.entry.id.encode_utf16())
}

fn raw_contains(text: &str, token: &Token, valid_text: Option<&str>) -> bool {
    if let Some(needle) = valid_text {
        text.contains(needle)
    } else {
        let units: Vec<_> = text.encode_utf16().collect();
        units.windows(token.len()).any(|window| window == token)
    }
}

fn rank_scope<'a>(
    scope: &str,
    scoped_documents: &[usize],
    documents: &[RecallDocument<'a>],
    options: RecallOptions,
    hits: &mut Vec<RecallHit<'a>>,
    work: &mut Work,
) -> Result<(), Error> {
    work.spend(scope.len())?;
    let tokens = tokenize(scope);
    let mut seen = BTreeSet::new();
    // Keep query order even though repeated tokens contribute only once.
    let query: Vec<_> = tokens.iter().filter(|token| seen.insert(*token)).collect();
    if query.is_empty() {
        return Ok(());
    }
    let mut screened = Vec::new();
    for index in scoped_documents {
        work.spend(1)?;
        let document = &documents[*index];
        let key = document.best_key(&seen, work)?;
        if !options.require_key_overlap || key.is_some() {
            screened.push((document, key));
        }
    }
    if screened.is_empty() {
        return Ok(());
    }

    // Statistics span the entire eligible corpus, not just key-screened
    // documents. The frozen scorer measures raw UTF-16 length and uses
    // case-sensitive substring document frequencies.
    let count = documents.len() as f64;
    let average = documents
        .iter()
        .map(|document| document.length)
        .sum::<usize>() as f64
        / count;
    let mut idfs = Vec::with_capacity(query.len());
    for token in &query {
        let valid = String::from_utf16(token).ok();
        let mut frequency = 0;
        for document in documents {
            work.spend(document.raw.len().saturating_add(token.len()))?;
            frequency += usize::from(raw_contains(&document.raw, token, valid.as_deref()));
        }
        let frequency = frequency as f64;
        idfs.push(
            ((count - frequency + 0.5) / (frequency + 0.5) + 1.0)
                .ln()
                .max(0.0),
        );
    }

    const K1: f64 = 1.2;
    const B: f64 = 0.75;
    for (document, key) in screened {
        work.spend(document.raw.len().saturating_add(query.len()))?;
        let mut counts = BTreeMap::<Token, usize>::new();
        for token in tokenize(&document.raw) {
            if seen.contains(&token) {
                *counts.entry(token).or_default() += 1;
            }
        }
        let length = document.length as f64;
        let mut score = 0.0;
        for (term, idf) in query.iter().zip(&idfs) {
            if let Some(&frequency) = counts.get(*term) {
                let frequency = frequency as f64;
                let normalized =
                    frequency * (K1 + 1.0) / (frequency + K1 * (1.0 - B + B * length / average));
                score += idf * normalized;
            }
        }
        if score > 0.0 && score >= options.min_score {
            hits.push(RecallHit {
                candidate_index: document.candidate_index,
                score,
                key,
            });
        }
    }
    Ok(())
}
