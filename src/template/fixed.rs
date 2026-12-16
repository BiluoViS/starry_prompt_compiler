//! Narrow preset projection for the paired, fixed-edition reader. No lookups:
//! only the host supplies the selected card and clock. Runtime values stay inert.
use super::{
    MAX_OUTPUT_BYTES, TemplateContext, TemplateEnvironment, TemplateState, TemplateTime,
    TemplateVariables, Text,
};
use crate::{
    Error,
    regex::{Engine, Rule},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    request: Request,
    card: BTreeMap<String, String>,
    time: TemplateTime,
    seed: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    user: String,
    description: String,
    variables: BTreeMap<String, String>,
    chat: BTreeMap<String, Value>,
    blocks: Vec<Block>,
    rules: Vec<Script>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Block {
    kind: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    pattern: String,
    flags: String,
    replacement: String,
}

#[derive(Serialize)]
pub struct Output {
    pub texts: Vec<String>,
    pub description: String,
    pub warnings: Vec<String>,
}

const INVALID: Error = Error::InvalidInput("invalid fixed preset");
const CHAT: &[(&str, &str)] = &[
    ("message_count", "messagecount"),
    ("idle_duration", "idleduration"),
    ("last_message", "lastmessage"),
    ("last_user_message", "lastusermessage"),
    ("last_char_message", "lastcharmessage"),
    ("input", "input"),
    ("snapshot_version", "snapshotversion"),
];

const CARD: &[(&str, &[&str])] = &[
    ("name", &["char", "charname"]),
    ("nickname", &["nickname"]),
    ("description", &["description"]),
    ("personality", &["personality"]),
    ("scenario", &["scenario"]),
    ("first_message", &["first_mes", "greeting"]),
    ("example_messages", &["mes_example", "examples"]),
    ("system_prompt", &["system_prompt", "char_system_prompt"]),
    (
        "post_history_instructions",
        &["post_history_instructions", "jailbreak"],
    ),
    ("character_version", &["char_version", "version"]),
    ("depth_prompt.text", &["depth_prompt.text"]),
];

#[derive(Default)]
struct References {
    chat: BTreeSet<&'static str>,
    variables: BTreeSet<String>,
    card: BTreeSet<&'static str>,
}

impl References {
    fn inspect(&mut self, text: &str) -> Result<(), Error> {
        let source = Text::authored(text);
        let mut outer_end = 0;
        for span in source.macros()? {
            let body = source.body(&span);
            let key = body.as_str().trim().to_ascii_lowercase();
            let nested = span.start < outer_end;
            outer_end = outer_end.max(span.end);
            if let Some(&(canonical, _)) = CHAT
                .iter()
                .find(|(name, alias)| key == *name || key == *alias)
            {
                if nested {
                    return Err(INVALID);
                }
                self.chat.insert(canonical);
            } else if let Some(&(name, _)) = CARD.iter().find(|(name, aliases)| {
                key.strip_prefix("char.") == Some(*name) || aliases.contains(&key.as_str())
            }) {
                self.card.insert(name);
            } else if let Some((command, args)) = body.command() {
                match command.as_str() {
                    "getvar" => {
                        let key = args.ok_or(INVALID)?.as_str().trim();
                        if nested
                            || key.is_empty()
                            || key.len() > 256
                            || key.contains(['{', '}', ':'])
                        {
                            return Err(INVALID);
                        }
                        self.variables.insert(key.to_owned());
                    }
                    "if" if !nested => {
                        let (subject, _) = args.and_then(|args| args.split()).ok_or(INVALID)?;
                        let key = subject.as_str().trim().to_ascii_lowercase();
                        if let Some(&(name, _)) = CARD.iter().find(|(name, aliases)| {
                            key.strip_prefix("char.") == Some(*name)
                                || aliases.contains(&key.as_str())
                        }) {
                            self.card.insert(name);
                        } else if !matches!(
                            key.as_str(),
                            "persona_description" | "user_description"
                        ) {
                            return Err(INVALID);
                        }
                    }
                    "if" | "chatid" | "chat_id" | "original" => return Err(INVALID),
                    "roll" | "random" | "pick" | "uuid" if nested => return Err(INVALID),
                    "roll" | "random" | "pick" | "uuid" => {}
                    _ if args.is_some() => return Err(INVALID),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

fn rules(scripts: Vec<Script>) -> Result<Vec<(Rule, bool)>, Error> {
    scripts
        .into_iter()
        .map(|s| {
            if s.pattern.is_empty()
                || s.flags.len() > 5
                || s.flags.chars().any(|c| !"gimsu".contains(c))
                || s.flags.chars().collect::<BTreeSet<_>>().len() != s.flags.len()
                || ["$<", "$'", "$`"].iter().any(|p| s.replacement.contains(p))
            {
                return Err(INVALID);
            }
            Ok((
                Rule {
                    pattern: format!("/{}/{}", s.pattern, s.flags),
                    replacement: s.replacement,
                    ..Default::default()
                },
                s.flags.contains('g'),
            ))
        })
        .collect()
}

pub fn compile(input: Input) -> Result<Output, Error> {
    let Request {
        user,
        description,
        variables,
        chat,
        blocks,
        rules: scripts,
    } = input.request;
    if blocks.is_empty()
        || blocks.len() > 128
        || scripts.len() > 64
        || variables.len() > 128
        || user.len() > 4096
        || blocks.iter().any(|b| {
            !matches!(
                b.kind.as_str(),
                "role"
                    | "persona"
                    | "scenario"
                    | "examples"
                    | "system"
                    | "depth"
                    | "history"
                    | "custom"
            )
        })
    {
        return Err(INVALID);
    }
    let mut refs = References::default();
    refs.inspect(&description)?;
    for b in &blocks {
        refs.inspect(&b.text)?;
    }
    if variables.keys().any(|k| !refs.variables.contains(k))
        || chat.keys().any(|k| !refs.chat.contains(k.as_str()))
    {
        return Err(INVALID);
    }
    let mut fields = BTreeMap::new();
    for &(name, alias) in CHAT {
        if !refs.chat.contains(name) {
            continue;
        }
        let rendered = match (name, chat.get(name)) {
            ("message_count" | "idle_duration", Some(v)) => v
                .as_u64()
                .filter(|n| *n <= 9_007_199_254_740_991)
                .ok_or(INVALID)?
                .to_string(),
            ("message_count" | "idle_duration", None) => "0".to_owned(),
            (_, Some(Value::String(value))) if value.len() <= 128 * 1024 => value.clone(),
            (_, None) => String::new(),
            _ => return Err(INVALID),
        };
        fields.insert(name.to_owned(), rendered.clone());
        fields.insert(alias.to_owned(), rendered);
    }
    let env = TemplateEnvironment {
        time: input.time,
        random_seed: Some(input.seed),
        variables: TemplateVariables {
            local: variables
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect(),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut state = TemplateState::new(&env)?;
    let context = TemplateContext {
        user_name: user,
        character_name: input.card.get("name").ok_or(INVALID)?.clone(),
        ..Default::default()
    };
    // Expand only selected authored card fields. Do not leak turn context into
    // those fields, or re-interpret values after inserting them into a block.
    let identity = BTreeMap::from([("char.name".to_owned(), context.character_name.clone())]);
    let mut card_bytes = 0;
    for &(name, aliases) in CARD {
        if !refs.card.contains(name) {
            continue;
        }
        let raw = input.card.get(name).map(String::as_str).unwrap_or_default();
        let value = if matches!(name, "name" | "nickname" | "character_version") {
            raw.to_owned()
        } else {
            for span in Text::authored(raw).macros()? {
                if !matches!(
                    raw[span.start + 2..span.end - 2]
                        .to_ascii_lowercase()
                        .as_str(),
                    "char"
                        | "charname"
                        | "char.name"
                        | "user"
                        | "persona"
                        | "newline"
                        | "nl"
                        | "trim"
                        | "noop"
                ) {
                    return Err(INVALID);
                }
            }
            state.expand_with_fields(raw, &context, Some(&identity))?
        };
        card_bytes += value.len();
        if card_bytes > MAX_OUTPUT_BYTES {
            return Err(Error::Limit("fixed card fields"));
        }
        fields.insert(format!("char.{name}"), value.clone());
        for alias in aliases {
            fields.insert((*alias).to_owned(), value.clone());
        }
    }
    let description = state.expand_with_fields(&description, &context, Some(&fields))?;
    fields.insert("persona_description".to_owned(), description.clone());
    fields.insert("user_description".to_owned(), description.clone());
    let mut size = description.len();
    let mut texts = Vec::with_capacity(blocks.len());
    let rules = rules(scripts)?;
    let mut engine = Engine::default();
    let mut work = 0;
    for b in blocks {
        let mut value = state.expand_with_fields(&b.text, &context, Some(&fields))?;
        if b.kind != "role" {
            for (rule, global) in &rules {
                work += value.len() + rule.pattern.len() + rule.replacement.len();
                if work > 16 * 1024 * 1024 {
                    return Err(Error::Limit("fixed regex input"));
                }
                value = engine.fixed_replace(rule, &value, *global)?;
            }
        }
        size += value.len();
        if size > MAX_OUTPUT_BYTES {
            return Err(Error::Limit("fixed output"));
        }
        texts.push(value);
    }
    Ok(Output {
        texts,
        description,
        warnings: Vec::new(),
    })
}
