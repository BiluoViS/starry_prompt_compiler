//! The same matcher and replacement logic is used by preview and production.

use std::collections::BTreeSet;

use perex::{
    Budget,
    compiler::{CompileError, Node, Range, prepare},
    executor::{ExecError, Frame, Scratch, Undo, find, is_match},
    input::Input,
    program::{Program, ProgramError},
};
use serde::{Deserialize, Serialize};

use crate::Error;

const PATTERN_BYTES: usize = 8 * 1024;
const TEXT_BYTES: usize = 1024 * 1024;
const OUTPUT_UNITS: usize = 1024 * 1024;
const MAX_MATCHES: usize = 32_768;
const MAX_CAPTURES: usize = 256;
const MAX_PREVIEW_CAPTURES: usize = 65_536;
const WORK: usize = 8_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    UserInput,
    AiOutput,
    Reasoning,
    SlashCommand,
    WorldInfo,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Substitution {
    #[default]
    None,
    Raw,
    Escaped,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub pattern: String,
    pub replacement: String,
    pub trim_strings: Vec<String>,
    pub placements: BTreeSet<Placement>,
    pub order: i32,
    pub disabled: bool,
    pub display_only: bool,
    pub prompt_only: bool,
    pub run_on_edit: bool,
    pub substitution: Substitution,
    pub min_depth: Option<i32>,
    pub max_depth: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    pub enabled: bool,
    pub placements: BTreeSet<Placement>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub placement: Placement,
    pub prompt: bool,
    pub display: bool,
    pub edit: bool,
    pub depth: Option<i32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Names<'a> {
    pub character: Option<&'a str>,
    pub user: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Match {
    /// End-exclusive offsets in UTF-16 code units, as used by Dart and JS.
    pub start: usize,
    pub end: usize,
    pub groups: Vec<Option<String>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Preview {
    pub text: String,
    pub matches: Vec<Match>,
}

struct Pattern {
    words: Vec<u32>,
    unicode: bool,
}

#[derive(Clone, Copy)]
enum Mode {
    Preview,
    Apply,
    Fixed { global: bool },
}

pub(crate) struct Engine {
    budget: Budget,
    replacement_work: usize,
    frames: Vec<Frame>,
    undo: Vec<Undo>,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            budget: Budget::new(WORK),
            replacement_work: WORK,
            frames: vec![Frame::default(); 4_096],
            undo: vec![Undo::default(); 16_384],
        }
    }
}

/// Preview a rule without needing chat state or a model.
pub fn preview(
    rule: &Rule,
    text: &str,
    character: Option<&str>,
    user: Option<&str>,
) -> Result<Preview, Error> {
    Engine::default().replace(rule, text, Names { character, user }, Mode::Preview)
}

/// Test a plain pattern or a `/pattern/flags` key against textual input.
pub fn matches(pattern: &str, text: &str) -> Result<bool, Error> {
    Engine::default().matches(pattern, text)
}

/// Apply the selected profile to a newly committed message or reasoning slot.
/// Historical display uses the stored result rather than reapplying rules.
pub fn display(
    rules: &Rules,
    text: &str,
    character: &str,
    user: &str,
    placement: Placement,
    depth: i32,
) -> Result<Option<String>, Error> {
    let target = Target {
        placement,
        prompt: false,
        display: true,
        edit: false,
        depth: Some(depth),
    };
    if text.is_empty() || !has_display_rules(rules, placement, depth) {
        return Ok(None);
    }
    let displayed = Engine::default().apply(
        rules,
        text,
        Names {
            character: Some(character),
            user: Some(user),
        },
        target,
        |_| {},
    )?;
    Ok((displayed != text).then_some(displayed))
}

/// Whether this profile may change text for the given committed slot.
pub fn has_display_rules(rules: &Rules, placement: Placement, depth: i32) -> bool {
    rules.enabled
        && rules.placements.contains(&placement)
        && rules.rules.iter().any(|rule| {
            applies(
                rule,
                Target {
                    placement,
                    prompt: false,
                    display: true,
                    edit: false,
                    depth: Some(depth),
                },
            )
        })
}

impl Engine {
    fn pattern(&mut self, source: &str) -> Result<Pattern, Error> {
        if source.len() > PATTERN_BYTES {
            return Err(Error::Limit("regex_pattern_size"));
        }
        let (pattern, flags) = delimited(source);
        let flags: String = "imsu"
            .chars()
            .filter(|flag| flags.contains(*flag))
            .collect();
        let capacity = pattern.len().saturating_mul(3).saturating_add(64);
        let mut nodes = vec![Node::default(); capacity];
        let mut ranges = vec![Range::default(); capacity];
        let plan = prepare(
            Input::utf8(pattern),
            &flags,
            &mut nodes,
            &mut ranges,
            &mut self.budget,
        )
        .map_err(compile_error)?;
        let mut words = vec![0; plan.required_words()];
        plan.emit(&mut words).map_err(compile_error)?;
        Ok(Pattern {
            words,
            unicode: flags.contains('u'),
        })
    }

    pub(crate) fn matches(&mut self, pattern: &str, text: &str) -> Result<bool, Error> {
        check_input(text)?;
        let pattern = self.pattern(pattern)?;
        let program = load(&pattern, &mut self.budget)?;
        if program.capture_count() > MAX_CAPTURES {
            return Err(Error::Limit("regex_capture_count"));
        }
        let mut registers = vec![0; program.register_count()];
        is_match(
            program,
            Input::utf8(text),
            0,
            Scratch {
                registers: &mut registers,
                frames: &mut self.frames,
                undo: &mut self.undo,
            },
            &mut self.budget,
        )
        .map_err(exec_error)
    }

    pub(crate) fn apply(
        &mut self,
        rules: &Rules,
        input: &str,
        names: Names<'_>,
        target: Target,
        mut diagnose: impl FnMut(&str),
    ) -> Result<String, Error> {
        if !rules.enabled || !rules.placements.contains(&target.placement) || input.is_empty() {
            return Ok(input.to_owned());
        }
        let mut ordered: Vec<_> = rules
            .rules
            .iter()
            .filter(|rule| applies(rule, target))
            .collect();
        ordered.sort_by_key(|rule| rule.order);
        let mut result = input.to_owned();
        for rule in ordered {
            match self.replace(rule, &result, names, Mode::Apply) {
                Ok(output) => result = output.text,
                Err(Error::InvalidInput("regex_syntax")) => diagnose(&rule.id),
                Err(error) => return Err(error),
            }
        }
        Ok(result)
    }

    pub(crate) fn fixed_replace(
        &mut self,
        rule: &Rule,
        text: &str,
        global: bool,
    ) -> Result<String, Error> {
        self.replace(
            rule,
            text,
            Names {
                character: None,
                user: None,
            },
            Mode::Fixed { global },
        )
        .map(|p| p.text)
    }

    fn replace(
        &mut self,
        rule: &Rule,
        text: &str,
        names: Names<'_>,
        mode: Mode,
    ) -> Result<Preview, Error> {
        check_input(text)?;
        if rule.disabled
            || rule.pattern.is_empty()
            || (text.is_empty() && !matches!(mode, Mode::Fixed { .. }))
        {
            return Ok(Preview {
                text: text.into(),
                matches: vec![],
            });
        }
        if rule.replacement.len() > PATTERN_BYTES
            || rule.trim_strings.len() > 128
            || rule
                .trim_strings
                .iter()
                .any(|item| item.len() > PATTERN_BYTES)
        {
            return Err(Error::Limit("regex_replacement_size"));
        }
        let source = match rule.substitution {
            Substitution::None => rule.pattern.clone(),
            Substitution::Raw => substitute_names(&rule.pattern, names, false)?,
            Substitution::Escaped => substitute_names(&rule.pattern, names, true)?,
        };
        let pattern = self.pattern(&source)?;
        let program = load(&pattern, &mut self.budget)?;
        if program.capture_count() > MAX_CAPTURES {
            return Err(Error::Limit("regex_capture_count"));
        }
        let mut registers = vec![0; program.register_count()];
        let mut spans = vec![None; program.capture_count()];
        let utf16: Vec<_> = text.encode_utf16().collect();
        let mut from = 0;
        let mut previous_end = 0;
        let mut output = Vec::with_capacity(utf16.len());
        let mut matches = Vec::new();
        let mut match_count = 0usize;
        let mut preview_capture_units = 0usize;
        while from <= utf16.len()
            && find(
                program,
                Input::utf8(text),
                from,
                Scratch {
                    registers: &mut registers,
                    frames: &mut self.frames,
                    undo: &mut self.undo,
                },
                &mut spans,
                &mut self.budget,
            )
            .map_err(exec_error)?
        {
            match_count += 1;
            if match_count > MAX_MATCHES {
                return Err(Error::Limit("regex_matches"));
            }
            let whole = spans[0].ok_or(Error::InvalidInput("regex_match_span"))?;
            let (start, end) = (whole.start(), whole.end());
            let groups: Vec<_> = spans
                .iter()
                .map(|span| span.map(|span| &utf16[span.start()..span.end()]))
                .collect();
            append(&mut output, utf16[previous_end..start].iter().copied())?;
            let replacement = if matches!(mode, Mode::Fixed { .. }) {
                fixed_replacement(&rule.replacement, &groups, &mut self.replacement_work)?
            } else {
                replacement(rule, &groups, program, names, &mut self.replacement_work)?
            };
            append(&mut output, replacement)?;
            previous_end = end;
            if matches!(mode, Mode::Preview) {
                preview_capture_units = preview_capture_units.saturating_add(
                    groups
                        .iter()
                        .map(|value| value.map_or(1, |text| text.len().max(1)))
                        .sum(),
                );
                if preview_capture_units > MAX_PREVIEW_CAPTURES {
                    return Err(Error::Limit("regex_preview_captures"));
                }
                matches.push(Match {
                    start,
                    end,
                    groups: groups
                        .into_iter()
                        .map(|value| value.map(String::from_utf16_lossy))
                        .collect(),
                });
            }
            if matches!(mode, Mode::Fixed { global: false }) {
                break;
            }
            from = if start < end {
                end
            } else {
                advance(&utf16, end, pattern.unicode)
            };
        }
        append(&mut output, utf16[previous_end..].iter().copied())?;
        let text = String::from_utf16(&output)
            .map_err(|_| Error::InvalidInput("regex_non_scalar_output"))?;
        Ok(Preview { text, matches })
    }
}

fn load<'a>(pattern: &'a Pattern, budget: &mut Budget) -> Result<Program<'a>, Error> {
    Program::from_words(&pattern.words, budget).map_err(|error| match error {
        ProgramError::WorkLimit => Error::Limit("regex_work"),
        _ => Error::InvalidInput("regex_program"),
    })
}

pub(crate) fn delimited(source: &str) -> (&str, &str) {
    if source.starts_with('/')
        && let Some(end) = source.rfind('/').filter(|end| *end > 0)
    {
        return (&source[1..end], &source[end + 1..]);
    }
    (source, "")
}

fn check_input(text: &str) -> Result<(), Error> {
    if text.len() > TEXT_BYTES {
        return Err(Error::Limit("regex_input_size"));
    }
    Ok(())
}

fn compile_error(error: CompileError) -> Error {
    match error {
        CompileError::Syntax { .. } => Error::InvalidInput("regex_syntax"),
        CompileError::Unsupported { .. } => Error::InvalidInput("regex_unsupported"),
        CompileError::InvalidProgram => Error::InvalidInput("regex_program"),
        CompileError::WorkLimit => Error::Limit("regex_work"),
        _ => Error::Limit("regex_compile_storage"),
    }
}

fn exec_error(error: ExecError) -> Error {
    match error {
        ExecError::WorkLimit => Error::Limit("regex_work"),
        ExecError::Frames | ExecError::Undo | ExecError::Registers | ExecError::Captures => {
            Error::Limit("regex_match_storage")
        }
        _ => Error::InvalidInput("regex_execution"),
    }
}

fn applies(rule: &Rule, target: Target) -> bool {
    !rule.disabled
        && rule.placements.contains(&target.placement)
        && (!rule.display_only || target.display)
        && (!rule.prompt_only || target.prompt)
        && (rule.display_only || rule.prompt_only || !(target.display || target.prompt))
        && (!target.edit || rule.run_on_edit)
        && target.depth.is_none_or(|depth| {
            rule.min_depth
                .filter(|value| *value >= -1)
                .is_none_or(|min| depth >= min)
                && rule
                    .max_depth
                    .filter(|value| *value >= 0)
                    .is_none_or(|max| depth <= max)
        })
}

fn advance(text: &[u16], position: usize, unicode: bool) -> usize {
    let pair = unicode
        && text
            .get(position)
            .is_some_and(|code| (0xd800..=0xdbff).contains(code))
        && text
            .get(position + 1)
            .is_some_and(|code| (0xdc00..=0xdfff).contains(code));
    position + if pair { 2 } else { 1 }
}

fn append(out: &mut Vec<u16>, value: impl IntoIterator<Item = u16>) -> Result<(), Error> {
    for unit in value {
        if out.len() == OUTPUT_UNITS {
            return Err(Error::Limit("regex_output_size"));
        }
        out.push(unit);
    }
    Ok(())
}

fn replace_units(
    text: &[u16],
    needle: &[u16],
    value: &[u16],
    insensitive: bool,
    work: &mut usize,
) -> Result<Vec<u16>, Error> {
    charge(
        work,
        text.len()
            .saturating_mul(needle.len().max(1))
            .saturating_add(value.len()),
    )?;
    let mut output = Vec::new();
    let mut at = 0;
    while at < text.len() {
        if !needle.is_empty()
            && text.get(at..at + needle.len()).is_some_and(|candidate| {
                candidate.iter().zip(needle).all(|(&actual, &expected)| {
                    actual == expected
                        || (insensitive
                            && actual <= 127
                            && (actual as u8).eq_ignore_ascii_case(&(expected as u8)))
                })
            })
        {
            append(&mut output, value.iter().copied())?;
            at += needle.len();
        } else {
            append(&mut output, [text[at]])?;
            at += 1;
        }
    }
    Ok(output)
}

// Fixed presets use String.replace tokens. Consume tokens once: captured text
// (including a literal "$1" or a macro) must never become another token.
fn fixed_replacement(
    source: &str,
    captures: &[Option<&[u16]>],
    work: &mut usize,
) -> Result<Vec<u16>, Error> {
    charge(work, source.len())?;
    let mut out = Vec::new();
    let mut rest = source;
    while !rest.is_empty() {
        if rest
            .get(..9)
            .is_some_and(|p| p.eq_ignore_ascii_case("{{match}}"))
        {
            append(&mut out, captures[0].unwrap_or_default().iter().copied())?;
            rest = &rest[9..];
            continue;
        }
        if let Some(tail) = rest.strip_prefix('$') {
            if let Some(next) = tail.strip_prefix('$') {
                out.push(b'$' as u16);
                rest = next;
                continue;
            }
            if let Some(next) = tail.strip_prefix('&') {
                append(&mut out, captures[0].unwrap_or_default().iter().copied())?;
                rest = next;
                continue;
            }
            let digits = tail.bytes().take(2).take_while(u8::is_ascii_digit).count();
            if let Some((n, index)) = (1..=digits).rev().find_map(|n| {
                let index = tail[..n].parse::<usize>().ok()?;
                (index > 0 && index < captures.len()).then_some((n, index))
            }) {
                append(
                    &mut out,
                    captures[index].unwrap_or_default().iter().copied(),
                )?;
                rest = &tail[n..];
                continue;
            }
        }
        let ch = rest.chars().next().expect("nonempty source");
        append(&mut out, ch.encode_utf16(&mut [0; 2]).iter().copied())?;
        rest = &rest[ch.len_utf8()..];
    }
    charge(work, out.len())?;
    Ok(out)
}

fn replacement(
    rule: &Rule,
    captures: &[Option<&[u16]>],
    program: Program<'_>,
    names: Names<'_>,
    work: &mut usize,
) -> Result<Vec<u16>, Error> {
    let encode = |source: &str| source.encode_utf16().collect::<Vec<_>>();
    let trim = |subject: &[u16], work: &mut usize| -> Result<Vec<u16>, Error> {
        let mut result = subject.to_vec();
        for token in &rule.trim_strings {
            if !token.is_empty() {
                result = replace_units(&result, &encode(token), &[], false, work)?;
            }
        }
        Ok(result)
    };
    let mut result = replace_units(
        &encode(&rule.replacement),
        &encode("{{match}}"),
        captures[0].unwrap_or_default(),
        true,
        work,
    )?;
    // Assets use the existing ordered substitution, including its $1/$10
    // precedence, rather than JavaScript String.replace's replacement grammar.
    for (index, capture) in captures.iter().enumerate() {
        let needle = encode(&format!("${index}"));
        charge(work, result.len().saturating_mul(needle.len()))?;
        if result
            .windows(needle.len())
            .any(|candidate| candidate == needle)
        {
            let trimmed = trim(capture.unwrap_or_default(), work)?;
            result = replace_units(&result, &needle, &trimmed, false, work)?;
        }
    }
    let mut named = Vec::new();
    let mut at = 0;
    const DOLLAR: u16 = b'$' as u16;
    const OPEN: u16 = b'<' as u16;
    const CLOSE: u16 = b'>' as u16;
    while at < result.len() {
        if result[at..].starts_with(&[DOLLAR, OPEN]) {
            match result[at + 2..].iter().position(|&code| code == CLOSE) {
                None => {
                    append(&mut named, result[at..].iter().copied())?;
                    break;
                }
                Some(end) if end > 0 => {
                    let name = &result[at + 2..at + 2 + end];
                    charge(work, name.len().saturating_mul(program.name_count().max(1)))?;
                    let capture = program
                        .named_groups()
                        .find(|group| group.name_units().eq(name.iter().copied()))
                        .into_iter()
                        .flat_map(|group| group.capture_indices())
                        .find_map(|&index| captures.get(index as usize).copied().flatten())
                        .unwrap_or_default();
                    append(&mut named, trim(capture, work)?)?;
                    at += end + 3;
                    continue;
                }
                Some(_) => {}
            }
        }
        append(&mut named, [result[at]])?;
        at += 1;
    }
    for (marker, value) in [("{{char}}", names.character), ("{{user}}", names.user)] {
        if let Some(value) = value {
            named = replace_units(&named, &encode(marker), &encode(value), true, work)?;
        }
    }
    Ok(named)
}

fn charge(remaining: &mut usize, amount: usize) -> Result<(), Error> {
    match remaining.checked_sub(amount) {
        Some(remaining_after) => {
            *remaining = remaining_after;
            Ok(())
        }
        None => Err(Error::Limit("regex_replacement_work")),
    }
}

fn substitute_names(text: &str, names: Names<'_>, escape: bool) -> Result<String, Error> {
    if text.len() > PATTERN_BYTES {
        return Err(Error::Limit("regex_pattern_size"));
    }
    let mut result = text.to_owned();
    for (marker, value) in [("{{char}}", names.character), ("{{user}}", names.user)] {
        if let Some(value) = value.filter(|_| result.to_ascii_lowercase().contains(marker)) {
            if value.len() > PATTERN_BYTES {
                return Err(Error::Limit("regex_pattern_size"));
            }
            let value = if escape {
                escape_name(value)
            } else {
                value.to_owned()
            };
            let mut offset = 0;
            let mut replaced = String::new();
            for (position, _) in result.to_ascii_lowercase().match_indices(marker) {
                if replaced.len() + (position - offset) + value.len() > PATTERN_BYTES {
                    return Err(Error::Limit("regex_pattern_size"));
                }
                replaced.push_str(&result[offset..position]);
                replaced.push_str(&value);
                offset = position + marker.len();
            }
            replaced.push_str(&result[offset..]);
            if replaced.len() > PATTERN_BYTES {
                return Err(Error::Limit("regex_pattern_size"));
            }
            result = replaced;
        }
    }
    Ok(result)
}

fn escape_name(text: &str) -> String {
    let mut output = String::new();
    for unit in text.chars() {
        match unit {
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{0b}' => output.push_str("\\v"),
            '\u{0c}' => output.push_str("\\f"),
            '\0' => output.push_str("\\0"),
            _ => {
                if ".^$*+?{}[]\\/|()".contains(unit) {
                    output.push('\\');
                }
                output.push(unit);
            }
        }
    }
    output
}
