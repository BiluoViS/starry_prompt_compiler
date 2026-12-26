use std::collections::BTreeMap;

use serde_json::{Number, Value};

use super::TemplateVariables;
use crate::Error;

const MAX_VARIABLES: usize = 1024;
const MAX_SCRATCH_BYTES: usize = 2 * 1024 * 1024;
const MAX_VALUE_BYTES: usize = 128 * 1024;
const MAX_NAME_BYTES: usize = 256;
const MAX_VALUE_DEPTH: usize = 32;

#[derive(Clone, Copy)]
enum Scope {
    Local,
    Global,
}

#[derive(Clone, Copy)]
enum Operation {
    Set,
    Add,
    Inc,
    Dec,
    Get,
}

#[derive(Clone, Copy)]
pub(super) struct VariableOp {
    name: &'static str,
    scope: Scope,
    operation: Operation,
}

impl VariableOp {
    const fn new(name: &'static str, scope: Scope, operation: Operation) -> Self {
        Self {
            name,
            scope,
            operation,
        }
    }

    pub(super) fn name(self) -> &'static str {
        self.name
    }

    pub(super) fn takes_value(self) -> bool {
        matches!(self.operation, Operation::Set | Operation::Add)
    }

    pub(super) fn is_add(self) -> bool {
        matches!(self.operation, Operation::Add)
    }
}

pub(super) const VARIABLE_PASSES: [VariableOp; 10] = {
    use Operation::{Add, Dec, Get, Inc, Set};
    use Scope::{Global, Local};
    [
        VariableOp::new("setvar", Local, Set),
        VariableOp::new("addvar", Local, Add),
        VariableOp::new("incvar", Local, Inc),
        VariableOp::new("decvar", Local, Dec),
        VariableOp::new("getvar", Local, Get),
        VariableOp::new("setglobalvar", Global, Set),
        VariableOp::new("addglobalvar", Global, Add),
        VariableOp::new("incglobalvar", Global, Inc),
        VariableOp::new("decglobalvar", Global, Dec),
        VariableOp::new("getglobalvar", Global, Get),
    ]
};

struct Slot {
    value: Value,
    cost: usize,
}

#[derive(Default)]
struct Slots {
    local: BTreeMap<String, Slot>,
    global: BTreeMap<String, Slot>,
}

impl Slots {
    fn at(&self, scope: Scope) -> &BTreeMap<String, Slot> {
        match scope {
            Scope::Local => &self.local,
            Scope::Global => &self.global,
        }
    }

    fn insert(&mut self, scope: Scope, name: String, slot: Slot) {
        match scope {
            Scope::Local => self.local.insert(name, slot),
            Scope::Global => self.global.insert(name, slot),
        };
    }
}

#[derive(Clone, Copy, Default)]
struct Usage {
    count: usize,
    cost: usize,
}

impl Usage {
    fn reserve(&mut self, cost: usize, previous: Option<usize>) -> Result<(), Error> {
        let count = self.count + usize::from(previous.is_none());
        let cost = self.cost - previous.unwrap_or(0) + cost;
        if count > MAX_VARIABLES || cost > MAX_SCRATCH_BYTES {
            return Err(Error::Limit("template scratch variables"));
        }
        self.count = count;
        self.cost = cost;
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Scratch {
    slots: Slots,
    usage: Usage,
}

impl Scratch {
    pub(super) fn new(seed: &TemplateVariables) -> Result<Self, Error> {
        let mut scratch = Self::default();
        for (name, value) in &seed.global {
            scratch.seed(Scope::Global, name, value)?;
            if !seed.local.contains_key(name) {
                scratch.seed(Scope::Local, name, value)?;
            }
        }
        for (name, value) in &seed.local {
            scratch.seed(Scope::Local, name, value)?;
        }
        Ok(scratch)
    }

    fn seed(&mut self, scope: Scope, name: &str, value: &Value) -> Result<(), Error> {
        let cost = slot_cost(name, value)?;
        self.usage.reserve(cost, None)?;
        self.slots.insert(
            scope,
            name.to_owned(),
            Slot {
                value: value.clone(),
                cost,
            },
        );
        Ok(())
    }

    pub(super) fn apply(&mut self, changes: Changes) {
        self.slots.local.extend(changes.slots.local);
        self.slots.global.extend(changes.slots.global);
        self.usage = changes.usage;
    }
}

pub(super) struct Changes {
    slots: Slots,
    usage: Usage,
    writes: usize,
}

impl Changes {
    pub(super) fn writes(&self) -> usize {
        self.writes
    }
}

pub(super) struct VariableTurn<'a> {
    scratch: &'a Scratch,
    changes: Changes,
}

impl<'a> VariableTurn<'a> {
    pub(super) fn new(scratch: &'a Scratch) -> Self {
        Self {
            scratch,
            changes: Changes {
                slots: Slots::default(),
                usage: scratch.usage,
                writes: 0,
            },
        }
    }

    pub(super) fn finish(self) -> Changes {
        self.changes
    }

    fn get(&self, scope: Scope, name: &str) -> Option<&Slot> {
        self.changes
            .slots
            .at(scope)
            .get(name)
            .or_else(|| self.scratch.slots.at(scope).get(name))
    }

    fn set(&mut self, scope: Scope, name: &str, value: Value) -> Result<(), Error> {
        let cost = slot_cost(name, &value)?;
        let previous = self.get(scope, name).map(|slot| slot.cost);
        self.changes.usage.reserve(cost, previous)?;
        self.changes
            .slots
            .insert(scope, name.to_owned(), Slot { value, cost });
        self.changes.writes += 1;
        Ok(())
    }

    pub(super) fn evaluate(
        &mut self,
        op: VariableOp,
        name: &str,
        value: Option<&str>,
    ) -> Result<String, Error> {
        if name.len() > MAX_NAME_BYTES {
            return Err(Error::Limit("template variable name"));
        }
        let current = self.get(op.scope, name).map(|slot| &slot.value);
        match op.operation {
            Operation::Get => Ok(render_read(current)),
            Operation::Set => {
                let value = value.unwrap_or_default();
                if value.len() > MAX_VALUE_BYTES {
                    return Err(Error::Limit("template variable value"));
                }
                self.set(op.scope, name, Value::String(value.to_owned()))?;
                Ok(String::new())
            }
            operation => {
                let delta = match operation {
                    Operation::Add => {
                        let value = value.unwrap_or_default();
                        if value.len() > MAX_VALUE_BYTES {
                            return Err(Error::Limit("template variable value"));
                        }
                        Value::String(value.to_owned())
                    }
                    Operation::Inc => Value::from(1),
                    Operation::Dec => Value::from(-1),
                    _ => unreachable!(),
                };
                let emit = !matches!(operation, Operation::Add);
                let (new, rendered) = add(current, delta, emit)?;
                self.set(op.scope, name, new)?;
                Ok(rendered)
            }
        }
    }
}

fn slot_cost(name: &str, value: &Value) -> Result<usize, Error> {
    if name.is_empty() {
        return Err(Error::InvalidInput("empty template variable name"));
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(Error::Limit("template variable name"));
    }
    Ok(name.len() + value_cost(value)?)
}

fn value_cost(value: &Value) -> Result<usize, Error> {
    fn spend(left: &mut usize, cost: usize) -> Result<(), Error> {
        *left = left
            .checked_sub(cost)
            .ok_or(Error::Limit("template variable value"))?;
        Ok(())
    }

    fn measure(value: &Value, depth: usize, left: &mut usize) -> Result<(), Error> {
        if depth > MAX_VALUE_DEPTH {
            return Err(Error::Limit("template variable nesting"));
        }
        // Charge each node as well as content, including empty collections.
        spend(left, 16)?;
        match value {
            Value::String(text) => spend(left, text.len())?,
            Value::Array(items) => {
                for item in items {
                    measure(item, depth + 1, left)?;
                }
            }
            Value::Object(items) => {
                for (key, item) in items {
                    spend(left, key.len())?;
                    measure(item, depth + 1, left)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    let mut left = MAX_VALUE_BYTES;
    measure(value, 0, &mut left)?;
    Ok(MAX_VALUE_BYTES - left)
}

#[derive(Clone, Copy)]
enum Numeric {
    Integer(i64),
    Float(f64),
}

impl Numeric {
    fn from_number(number: &Number) -> Self {
        match number.as_i64() {
            Some(value) => Self::Integer(value),
            None => Self::Float(number.as_f64().expect("JSON number")),
        }
    }

    fn parse(text: &str, coerce_integer: bool) -> Option<Self> {
        let text = text.trim();
        let value = match text {
            "NaN" | "+NaN" | "-NaN" => f64::NAN,
            "Infinity" | "+Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            _ if text
                .bytes()
                .any(|b| b.is_ascii_alphabetic() && !matches!(b, b'e' | b'E')) =>
            {
                return None;
            }
            _ => text.parse::<f64>().ok()?,
        };
        if coerce_integer && value.fract() == 0.0 {
            Some(Self::Integer(value as i64))
        } else {
            Some(Self::Float(value))
        }
    }

    fn float(self) -> f64 {
        match self {
            Self::Integer(value) => value as f64,
            Self::Float(value) => value,
        }
    }

    fn render(self) -> String {
        match self {
            Self::Integer(value) => value.to_string(),
            Self::Float(value) if value.is_nan() => "NaN".into(),
            Self::Float(value) if value == f64::INFINITY => "Infinity".into(),
            Self::Float(value) if value == f64::NEG_INFINITY => "-Infinity".into(),
            Self::Float(value) => {
                if value != 0.0 && !(1e-6..1e21).contains(&value.abs()) {
                    let text = format!("{value:e}");
                    let (significand, exponent) =
                        text.split_once('e').expect("scientific notation");
                    if exponent.starts_with('-') {
                        text
                    } else {
                        format!("{significand}e+{exponent}")
                    }
                } else {
                    let mut text = value.to_string();
                    if !text.contains('.') {
                        text.push_str(".0");
                    }
                    text
                }
            }
        }
    }
}

fn numeric(value: &Value, coerce_integer: bool) -> Option<Numeric> {
    match value {
        Value::String(text) => Numeric::parse(text, coerce_integer),
        Value::Number(value) => Some(Numeric::from_number(value)),
        _ => None,
    }
}

fn render_read(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(value) => {
            if let Some(number) = numeric(value, true) {
                number.render()
            } else {
                let mut out = String::new();
                render(value, &mut out);
                out
            }
        }
    }
}

fn render(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Value::Number(value) => out.push_str(&Numeric::from_number(value).render()),
        Value::String(text) => out.push_str(text),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                render(item, out);
            }
            out.push(']');
        }
        Value::Object(items) => {
            out.push('{');
            for (index, (key, item)) in items.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                out.push_str(key);
                out.push_str(": ");
                render(item, out);
            }
            out.push('}');
        }
    }
}

fn add(current: Option<&Value>, delta: Value, emit: bool) -> Result<(Value, String), Error> {
    let array = match current {
        Some(Value::Array(items)) => Some(items.clone()),
        Some(Value::String(text)) if text.trim_start().starts_with('[') => {
            serde_json::from_str::<Vec<Value>>(text).ok()
        }
        _ => None,
    };
    if let Some(mut items) = array {
        items.push(delta);
        let list = Value::Array(items);
        value_cost(&list)?;
        let serialized = serde_json::to_string(&list)
            .map_err(|_| Error::InvalidInput("template variable array"))?;
        let mut out = String::new();
        if emit {
            render(&list, &mut out);
        }
        return Ok((Value::String(serialized), out));
    }

    if let Some((a, b)) = current
        .and_then(|value| numeric(value, true))
        .zip(numeric(&delta, false))
    {
        let (result, number) = match (a, b) {
            (Numeric::Integer(a), Numeric::Integer(b)) => {
                let value = a
                    .checked_add(b)
                    .ok_or(Error::Limit("template integer arithmetic"))?;
                (Numeric::Integer(value), Number::from(value))
            }
            (a, b) => {
                let value = a.float() + b.float();
                let number = Number::from_f64(value)
                    .ok_or(Error::InvalidInput("template non-finite arithmetic"))?;
                (Numeric::Float(value), number)
            }
        };
        let out = if emit { result.render() } else { String::new() };
        return Ok((Value::Number(number), out));
    }

    let mut value = render_read(current);
    render(&delta, &mut value);
    let out = if emit { value.clone() } else { String::new() };
    Ok((Value::String(value), out))
}
