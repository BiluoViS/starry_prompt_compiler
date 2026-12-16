//! Expand authored template units against one explicit turn environment.

pub mod fixed;
mod syntax;
mod variables;

use std::collections::BTreeMap;
use std::ops::Range;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use self::syntax::{Body, Text};
use self::variables::{Scratch, VARIABLE_PASSES, VariableOp, VariableTurn};
use crate::Error;

const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 2 * MAX_INPUT_BYTES;
const MAX_MACROS: usize = 16_384;
const MAX_RANDOM_DRAWS: usize = 65_536;
const MAX_DICE: u64 = 4096;
const MAX_RANDOM_BOUND: u64 = 1 << 32;

/// The host formats all clock values from the same instant, zone, and locale.
/// The compiler does not read or infer any of those from the machine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TemplateTime {
    pub time: String,
    pub time_12h: String,
    pub date: String,
    pub date_local: String,
    pub weekday: String,
    pub day: String,
    pub month: String,
    pub year: String,
    pub datetime: String,
    pub iso_date: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TemplateVariables {
    /// Current conversation's explicit overrides, over the initial global values.
    pub local: BTreeMap<String, Value>,
    pub global: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TemplateEnvironment {
    pub time: TemplateTime,
    /// Replay of zero-based bounded draws. A draw must be less than the
    /// requested upper bound. Unused suffix entries are not consumed.
    pub random_draws: Vec<u64>,
    /// Seed for normal execution. Mutually exclusive with a nonempty replay
    /// tape. The host is responsible for obtaining an appropriate seed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub random_seed: Option<u64>,
    pub variables: TemplateVariables,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TemplateContext {
    pub user_name: String,
    pub user_description: String,
    pub character_name: String,
    pub character_description: String,
    pub character_personality: String,
    pub character_scenario: String,
    pub character_first_message: String,
    pub character_examples: String,
    pub character_system_prompt: String,
    pub character_version: String,
    pub post_history_instructions: String,
    pub chat_id: String,
    pub message_count: u64,
    pub last_message: String,
    pub last_user_message: String,
    pub last_character_message: String,
    pub current_input: String,
    pub original_prompt: String,
    pub idle_duration: i64,
}

impl Default for TemplateContext {
    fn default() -> Self {
        Self {
            user_name: "User".into(),
            user_description: String::new(),
            character_name: "Assistant".into(),
            character_description: String::new(),
            character_personality: String::new(),
            character_scenario: String::new(),
            character_first_message: String::new(),
            character_examples: String::new(),
            character_system_prompt: String::new(),
            character_version: String::new(),
            post_history_instructions: String::new(),
            chat_id: String::new(),
            message_count: 0,
            last_message: String::new(),
            last_user_message: String::new(),
            last_character_message: String::new(),
            current_input: String::new(),
            original_prompt: String::new(),
            idle_duration: 0,
        }
    }
}

/// Scratch state for one turn of one conversation. Expand each authored unit
/// once and reuse the returned text for all its output instances.
pub struct TemplateState<'a> {
    time: &'a TemplateTime,
    scratch: Scratch,
    random: Random<'a>,
    variable_writes: usize,
}

impl<'a> TemplateState<'a> {
    pub fn new(environment: &'a TemplateEnvironment) -> Result<Self, Error> {
        if environment.random_draws.len() > MAX_RANDOM_DRAWS {
            return Err(Error::Limit("template random tape"));
        }
        let source = match environment.random_seed {
            Some(seed) if environment.random_draws.is_empty() => DrawSource::Seeded(seed),
            Some(_) => return Err(Error::InvalidInput("conflicting template random sources")),
            None => DrawSource::Replay(&environment.random_draws),
        };
        Ok(Self {
            time: &environment.time,
            scratch: Scratch::new(&environment.variables)?,
            random: Random {
                source,
                consumed: 0,
            },
            variable_writes: 0,
        })
    }

    pub fn draws_consumed(&self) -> usize {
        self.random.consumed
    }

    pub(crate) fn draw(&mut self, upper: u64) -> Result<u64, Error> {
        self.random.draw(upper)
    }

    pub fn variable_writes(&self) -> usize {
        self.variable_writes
    }

    /// Only authored source enters this function. The caller passes literal
    /// units through unchanged. Inserted user input, history, names, clock,
    /// original prompt, and variable values cannot introduce template syntax.
    /// An error leaves the turn's variables and draw cursor unchanged.
    pub fn expand(&mut self, text: &str, context: &TemplateContext) -> Result<String, Error> {
        self.expand_with_fields(text, context, None)
    }

    fn expand_with_fields(
        &mut self,
        text: &str,
        context: &TemplateContext,
        fields: Option<&BTreeMap<String, String>>,
    ) -> Result<String, Error> {
        if text.len() > MAX_INPUT_BYTES {
            return Err(Error::Limit("template input bytes"));
        }
        if !text.contains("{{") {
            return Ok(text.to_owned());
        }
        let mut evaluation = Evaluation {
            fields,
            context,
            time: self.time,
            random: self.random,
            variables: VariableTurn::new(&self.scratch),
        };
        let mut text = Text::authored(text);
        let mut macros = text.macros()?;
        for pass in MACRO_PASSES
            .iter()
            .copied()
            .chain(VARIABLE_PASSES.into_iter().map(Pass::Variable))
        {
            if macros.is_empty() {
                break;
            }
            if let Some(next) = evaluation.rewrite(&text, &macros, pass)? {
                text = next;
                macros = text.macros()?;
            }
        }
        if fields.is_some() && !macros.is_empty() {
            return Err(Error::InvalidInput("unsupported fixed macro"));
        }
        let Evaluation {
            variables, random, ..
        } = evaluation;
        let changes = variables.finish();
        self.variable_writes = self
            .variable_writes
            .checked_add(changes.writes())
            .ok_or(Error::Limit("template variable writes"))?;
        self.scratch.apply(changes);
        self.random = random;
        Ok(text.into_string())
    }
}

#[derive(Clone, Copy)]
enum DrawSource<'a> {
    Replay(&'a [u64]),
    Seeded(u64),
}

#[derive(Clone, Copy)]
struct Random<'a> {
    source: DrawSource<'a>,
    consumed: usize,
}

impl Random<'_> {
    fn draw(&mut self, upper: u64) -> Result<u64, Error> {
        if upper == 0 {
            return Err(Error::InvalidInput("zero template random bound"));
        }
        if upper > MAX_RANDOM_BOUND {
            return Err(Error::Limit("template random bound"));
        }
        if self.consumed == MAX_RANDOM_DRAWS {
            return Err(Error::Limit("template random draws"));
        }
        let value = match self.source {
            DrawSource::Replay(draws) => {
                let value = *draws
                    .get(self.consumed)
                    .ok_or(Error::InvalidInput("template random tape exhausted"))?;
                if value >= upper {
                    return Err(Error::InvalidInput("template random draw out of range"));
                }
                value
            }
            DrawSource::Seeded(seed) => {
                let (next, value) = bounded_seeded_draw(seed, upper)
                    .ok_or(Error::Limit("template random rejection attempts"))?;
                self.source = DrawSource::Seeded(next);
                value
            }
        };
        self.consumed += 1;
        Ok(value)
    }
}

fn bounded_seeded_draw(mut seed: u64, upper: u64) -> Option<(u64, u64)> {
    let threshold = upper.wrapping_neg() % upper;
    for _ in 0..32 {
        // SplitMix64, with rejection to avoid modulo bias at arbitrary bounds.
        seed = seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = seed;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^= value >> 31;
        if value >= threshold {
            return Some((seed, value % upper));
        }
    }
    None
}

#[derive(Clone, Copy)]
enum Pass {
    Random,
    Range,
    Roll,
    Pick,
    Uuid,
    Conditional,
    Clock,
    CardIdentity,
    AuthoredField(&'static str),
    UserIdentity,
    Chat,
    Special,
    Variable(VariableOp),
}

// The reference runs random families, conditionals, fields, and scratch
// operations in separate passes. Source order matters within each pass.
const MACRO_PASSES: &[Pass] = &[
    Pass::Random,
    Pass::Range,
    Pass::Roll,
    Pass::Pick,
    Pass::Uuid,
    Pass::Conditional,
    Pass::Clock,
    Pass::CardIdentity,
    Pass::AuthoredField("description"),
    Pass::AuthoredField("personality"),
    Pass::AuthoredField("scenario"),
    Pass::AuthoredField("first_mes"),
    Pass::AuthoredField("greeting"),
    Pass::AuthoredField("mes_example"),
    Pass::AuthoredField("examples"),
    Pass::AuthoredField("system_prompt"),
    Pass::AuthoredField("char_system_prompt"),
    Pass::AuthoredField("post_history_instructions"),
    Pass::AuthoredField("jailbreak"),
    Pass::UserIdentity,
    Pass::AuthoredField("user_description"),
    Pass::AuthoredField("persona_description"),
    Pass::Chat,
    Pass::Special,
];

struct Evaluation<'a, 'random> {
    fields: Option<&'a BTreeMap<String, String>>,
    context: &'a TemplateContext,
    time: &'a TemplateTime,
    random: Random<'random>,
    variables: VariableTurn<'a>,
}

enum Replacement<'a> {
    Literal(&'a str),
    Authored(&'a str),
    OwnedLiteral(String),
    Source(Range<usize>),
}

impl<'a> Evaluation<'a, '_> {
    fn rewrite(
        &mut self,
        source: &Text,
        macros: &[Range<usize>],
        pass: Pass,
    ) -> Result<Option<Text>, Error> {
        let mut output = None;
        let mut copied = 0;
        for span in macros {
            if span.start < copied {
                continue;
            }
            let body = source.body(span);
            let Some(replacement) = self.replace(body, pass)? else {
                continue;
            };
            let dest = output.get_or_insert_with(Text::default);
            dest.push_slice(source, copied..span.start)?;
            match replacement {
                Replacement::Literal(value) => dest.push(value, true)?,
                Replacement::Authored(value) => dest.push(value, false)?,
                Replacement::OwnedLiteral(value) => dest.push(&value, true)?,
                Replacement::Source(range) => dest.push_slice(source, range)?,
            }
            copied = span.end;
        }
        if let Some(output) = &mut output {
            output.push_slice(source, copied..source.len())?;
        }
        Ok(output)
    }

    fn replace(&mut self, body: Body<'_>, pass: Pass) -> Result<Option<Replacement<'a>>, Error> {
        if matches!(pass, Pass::CardIdentity)
            && let Some(fields) = self.fields
            && let Some(value) = fields.get(&body.as_str().trim().to_ascii_lowercase())
        {
            return Ok(Some(Replacement::Literal(value)));
        }
        let Some((name, args)) = body.command() else {
            return Ok(None);
        };
        let context = self.context;
        let replacement = match pass {
            Pass::Random if name == "random" && args.is_none() => {
                Replacement::OwnedLiteral(self.random.draw(101)?.to_string())
            }
            Pass::Range if name == "random" => {
                let Some((min, max)) = args.and_then(|args| args.split()) else {
                    return Ok(None);
                };
                let (min, max) = (min.as_str(), max.as_str());
                if !is_decimal(min) || !is_decimal(max) {
                    return Ok(None);
                }
                let (min, max) = (parse_decimal(min)?, parse_decimal(max)?);
                let value = if min >= max {
                    min
                } else {
                    min + self.random.draw(max - min + 1)?
                };
                Replacement::OwnedLiteral(value.to_string())
            }
            Pass::Roll if name == "roll" => {
                let Some((count, sides)) =
                    args.and_then(|args| args.as_str().split_once(['d', 'D']))
                else {
                    return Ok(None);
                };
                if (!count.is_empty() && !is_decimal(count)) || !is_decimal(sides) {
                    return Ok(None);
                }
                let count = if count.is_empty() {
                    1
                } else {
                    parse_decimal(count)?
                };
                let sides = parse_decimal(sides)?;
                let mut total = 0;
                if sides != 0 && count != 0 {
                    if count > MAX_DICE {
                        return Err(Error::Limit("template dice count"));
                    }
                    for _ in 0..count {
                        total += self.random.draw(sides)? + 1;
                    }
                }
                Replacement::OwnedLiteral(total.to_string())
            }
            Pass::Pick if name == "pick" => {
                let Some(mut rest) =
                    args.filter(|args| !args.as_str().is_empty() && !args.has_stray_close())
                else {
                    return Ok(None);
                };
                let mut options = Vec::new();
                while let Some((head, tail)) = rest.split() {
                    if options.len() == MAX_MACROS - 1 {
                        return Err(Error::Limit("template pick options"));
                    }
                    options.push(head);
                    rest = tail;
                }
                options.push(rest);
                let selected = self.random.draw(options.len() as u64)? as usize;
                Replacement::Source(options[selected].range())
            }
            Pass::Uuid if name == "uuid" && args.is_none() => {
                Replacement::OwnedLiteral(self.uuid()?)
            }
            Pass::Conditional if name == "if" => {
                let Some((subject, then)) = args.and_then(|args| args.split()) else {
                    return Ok(None);
                };
                if subject.has_syntax(':') || subject.has_active_macro() || then.has_stray_close() {
                    return Ok(None);
                }
                if let Some(fields) = self.fields {
                    let key = subject.as_str().trim().to_ascii_lowercase();
                    let value = fields
                        .get(&key)
                        .ok_or(Error::InvalidInput("unsupported fixed condition"))?
                        .trim();
                    let truth =
                        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false");
                    return Ok(Some(match then.split() {
                        Some((yes, no)) => {
                            Replacement::Source(if truth { yes } else { no }.range())
                        }
                        None if truth => Replacement::Source(then.range()),
                        None => Replacement::Literal(""),
                    }));
                }
                // The Dart simple-if pass consumes the entire then tail,
                // including any ::else text, before the if-else pass can run.
                if condition(subject.as_str()) {
                    Replacement::Source(then.range())
                } else {
                    Replacement::Literal("")
                }
            }
            Pass::Variable(op) if name == op.name() => {
                let Some(args) = args.filter(|args| !args.has_stray_close()) else {
                    return Ok(None);
                };
                let (key, value) = if op.takes_value() {
                    let Some((key, value)) = args.split() else {
                        return Ok(None);
                    };
                    if key.has_syntax(':') || (op.is_add() && value.as_str().is_empty()) {
                        return Ok(None);
                    }
                    (key, Some(value.as_str()))
                } else {
                    (args, None)
                };
                if key.as_str().is_empty() || key.has_active_macro() {
                    return Ok(None);
                }
                Replacement::OwnedLiteral(self.variables.evaluate(
                    op,
                    key.as_str().trim(),
                    value,
                )?)
            }
            _ if args.is_some() => return Ok(None),
            Pass::Clock => Replacement::Literal(match name.as_str() {
                "time" => &self.time.time,
                "time_12h" => &self.time.time_12h,
                "date" => &self.time.date,
                "date_local" => &self.time.date_local,
                "weekday" => &self.time.weekday,
                "day" => &self.time.day,
                "month" => &self.time.month,
                "year" => &self.time.year,
                "datetime" => &self.time.datetime,
                "iso_date" => &self.time.iso_date,
                _ => return Ok(None),
            }),
            Pass::CardIdentity => Replacement::Literal(match name.as_str() {
                "char" | "charname" => &context.character_name,
                "char_version" | "version" => &context.character_version,
                _ => return Ok(None),
            }),
            Pass::AuthoredField(alias) if name == alias => Replacement::Authored(match alias {
                "description" => &context.character_description,
                "personality" => &context.character_personality,
                "scenario" => &context.character_scenario,
                "first_mes" | "greeting" => &context.character_first_message,
                "mes_example" | "examples" => &context.character_examples,
                "system_prompt" | "char_system_prompt" => &context.character_system_prompt,
                "post_history_instructions" | "jailbreak" => &context.post_history_instructions,
                "user_description" | "persona_description" => &context.user_description,
                _ => return Ok(None),
            }),
            Pass::UserIdentity if matches!(name.as_str(), "user" | "persona") => {
                Replacement::Literal(&context.user_name)
            }
            Pass::Chat => match name.as_str() {
                "lastmessage" | "last_message" => Replacement::Literal(&context.last_message),
                "lastusermessage" | "last_user_message" => {
                    Replacement::Literal(&context.last_user_message)
                }
                "lastcharmessage" | "last_char_message" => {
                    Replacement::Literal(&context.last_character_message)
                }
                "messagecount" | "message_count" => {
                    Replacement::OwnedLiteral(context.message_count.to_string())
                }
                "chatid" | "chat_id" => Replacement::Literal(&context.chat_id),
                _ => return Ok(None),
            },
            Pass::Special => match name.as_str() {
                "newline" | "nl" => Replacement::Literal("\n"),
                "trim" | "noop" => Replacement::Literal(""),
                "original" => Replacement::Literal(&context.original_prompt),
                "input" => Replacement::Literal(&context.current_input),
                "idle_duration" => Replacement::OwnedLiteral(context.idle_duration.to_string()),
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(replacement))
    }

    fn uuid(&mut self) -> Result<String, Error> {
        let mut uuid = String::with_capacity(36);
        for index in 0..36 {
            let digit = match index {
                8 | 13 | 18 | 23 => '-',
                14 => '4',
                19 => b"89ab"[self.random.draw(4)? as usize] as char,
                _ => b"0123456789abcdef"[self.random.draw(16)? as usize] as char,
            };
            uuid.push(digit);
        }
        Ok(uuid)
    }
}

fn is_decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_decimal(text: &str) -> Result<u64, Error> {
    text.parse::<i64>()
        .map(|value| value as u64)
        .map_err(|_| Error::Limit("template numeric argument"))
}

fn condition(mut text: &str) -> bool {
    let mut negate = false;
    text = text.trim();
    while let Some(rest) = text.strip_prefix('!') {
        negate = !negate;
        text = rest.trim();
    }
    for (operator, equal) in [("==", true), ("!=", false)] {
        if let Some((left, right)) = text.split_once(operator)
            && !right.contains(operator)
        {
            return ((left.trim() == right.trim()) == equal) != negate;
        }
    }
    (!text.is_empty() && text != "0" && !text.eq_ignore_ascii_case("false")) != negate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_and_template_draws_share_one_cursor() {
        let env = TemplateEnvironment {
            random_draws: vec![24, 99],
            ..TemplateEnvironment::default()
        };
        let mut state = TemplateState::new(&env).unwrap();
        assert_eq!(
            state.draw(0),
            Err(Error::InvalidInput("zero template random bound"))
        );
        assert_eq!(state.draw(100), Ok(24));
        assert_eq!(
            state.expand("{{random}}", &TemplateContext::default()),
            Ok("99".into())
        );
        assert_eq!(state.draws_consumed(), 2);
    }
}
