use std::ops::Range;

use crate::Error;

use super::{MAX_MACROS, MAX_OUTPUT_BYTES};

const MAX_NESTING: usize = 64;

/// Literal ranges can supply argument values, but cannot supply delimiters.
#[derive(Default)]
pub(super) struct Text {
    text: String,
    literal: Vec<Range<usize>>,
}

impl Text {
    pub(super) fn authored(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            literal: Vec::new(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.text.len()
    }

    pub(super) fn into_string(self) -> String {
        self.text
    }

    pub(super) fn push(&mut self, value: &str, literal: bool) -> Result<(), Error> {
        let start = self.len();
        if value.len() > MAX_OUTPUT_BYTES - start {
            return Err(Error::Limit("template output bytes"));
        }
        self.text.push_str(value);
        if literal && !value.is_empty() {
            self.mark_literal(start..self.len());
        }
        Ok(())
    }

    pub(super) fn push_slice(&mut self, source: &Self, range: Range<usize>) -> Result<(), Error> {
        let offset = self.len();
        self.push(&source.text[range.clone()], false)?;
        for literal in source.literal[source
            .literal
            .partition_point(|part| part.end <= range.start)..]
            .iter()
            .take_while(|part| part.start < range.end)
        {
            self.mark_literal(
                offset + literal.start.saturating_sub(range.start)
                    ..offset + literal.end.min(range.end) - range.start,
            );
        }
        Ok(())
    }

    fn mark_literal(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        if let Some(last) = self.literal.last_mut()
            && last.end == range.start
        {
            last.end = range.end;
            return;
        }
        self.literal.push(range);
    }

    fn has_literal(&self, start: usize, end: usize) -> bool {
        let next = self.literal.partition_point(|part| part.end <= start);
        self.literal.get(next).is_some_and(|part| part.start < end)
    }

    // Keep opening order so an enclosing macro can consume its body before
    // this pass looks at candidates inside it.
    pub(super) fn macros(&self) -> Result<Vec<Range<usize>>, Error> {
        let bytes = self.text.as_bytes();
        let mut spans: Vec<Range<usize>> = Vec::new();
        let mut opens = Vec::new();
        let mut index = 0;
        while index + 1 < bytes.len() {
            match &bytes[index..index + 2] {
                b"{{" if !self.has_literal(index, index + 2) => {
                    // The old matcher finds {{user}} inside {{{user}}}.
                    if bytes.get(index + 2) == Some(&b'{')
                        && !self.has_literal(index + 2, index + 3)
                    {
                        index += 1;
                        continue;
                    }
                    if opens.len() == MAX_NESTING {
                        return Err(Error::Limit("template macro nesting"));
                    }
                    if spans.len() == MAX_MACROS {
                        return Err(Error::Limit("template macro count"));
                    }
                    opens.push(spans.len());
                    spans.push(index..index);
                    index += 2;
                }
                b"}}" if !opens.is_empty() && !self.has_literal(index, index + 2) => {
                    let open = opens.pop().expect("opening brace was checked");
                    spans[open].end = index + 2;
                    index += 2;
                }
                _ => index += 1,
            }
        }
        spans.retain(|span| !span.is_empty());
        Ok(spans)
    }

    pub(super) fn body<'a>(&'a self, span: &Range<usize>) -> Body<'a> {
        Body {
            source: self,
            start: span.start + 2,
            end: span.end - 2,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Body<'a> {
    source: &'a Text,
    start: usize,
    end: usize,
}

impl<'a> Body<'a> {
    pub(super) fn range(self) -> Range<usize> {
        self.start..self.end
    }

    pub(super) fn as_str(self) -> &'a str {
        &self.source.text[self.range()]
    }

    pub(super) fn command(self) -> Option<(String, Option<Self>)> {
        let bytes = self.as_str().as_bytes();
        let mut len = 0;
        while bytes
            .get(len)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            len += 1;
            if len > 32 {
                return None;
            }
        }
        if len == 0 || self.source.has_literal(self.start, self.start + len) {
            return None;
        }
        let args = if len == bytes.len() {
            None
        } else if bytes[len..].starts_with(b"::")
            && !self
                .source
                .has_literal(self.start + len, self.start + len + 2)
        {
            Some(Self {
                start: self.start + len + 2,
                ..self
            })
        } else {
            return None;
        };
        Some((self.as_str()[..len].to_ascii_lowercase(), args))
    }

    pub(super) fn has_syntax(self, needle: char) -> bool {
        self.as_str().match_indices(needle).any(|(index, _)| {
            !self
                .source
                .has_literal(self.start + index, self.start + index + 1)
        })
    }

    pub(super) fn has_active_macro(self) -> bool {
        self.as_str().match_indices("{{").any(|(index, _)| {
            !self
                .source
                .has_literal(self.start + index, self.start + index + 2)
        })
    }

    pub(super) fn has_stray_close(self) -> bool {
        let bytes = self.source.text.as_bytes();
        let mut depth = 0usize;
        let mut index = self.start;
        while index < self.end {
            if index + 1 < self.end
                && matches!(&bytes[index..index + 2], b"{{" | b"}}")
                && !self.source.has_literal(index, index + 2)
            {
                match &bytes[index..index + 2] {
                    b"{{" => {
                        depth += 1;
                        index += 2;
                        continue;
                    }
                    b"}}" if depth != 0 => {
                        depth -= 1;
                        index += 2;
                        continue;
                    }
                    _ => (),
                }
            }
            if bytes[index] == b'}' && !self.source.has_literal(index, index + 1) {
                return true;
            }
            index += 1;
        }
        false
    }

    pub(super) fn split(self) -> Option<(Self, Self)> {
        let bytes = self.source.text.as_bytes();
        let mut depth = 0usize;
        let mut index = self.start;
        while index + 1 < self.end {
            let pair = &bytes[index..index + 2];
            if matches!(pair, b"{{" | b"}}" | b"::") && !self.source.has_literal(index, index + 2) {
                match pair {
                    b"::" if depth == 0 => {
                        return Some((
                            Self { end: index, ..self },
                            Self {
                                start: index + 2,
                                ..self
                            },
                        ));
                    }
                    b"{{" => depth += 1,
                    b"}}" => depth = depth.saturating_sub(1),
                    _ => (),
                }
                index += 2;
            } else {
                index += 1;
            }
        }
        None
    }
}
