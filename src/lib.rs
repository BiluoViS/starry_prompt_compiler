//! Compile authorized source material into frozen units and position constraints.
//! Model capacity, history materialization and all I/O belong to the caller.

#![forbid(unsafe_code)]

pub mod admission;
mod character;
pub mod knowledge;
mod plan;
pub mod regex;
pub mod template;

pub use character::{Card, CardField, CardProjection, DepthPrompt, Speaker};
pub use plan::*;

/// Source identity of the compiler actually linked into this program.
pub const BUILD_ID: &str = env!("STARRY_PROMPT_COMPILER_BUILD_ID");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidInput(&'static str),
    Limit(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, writer: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(code) => write!(writer, "invalid input: {code}"),
            Self::Limit(code) => write!(writer, "limit exceeded: {code}"),
        }
    }
}

impl std::error::Error for Error {}

/// Run standalone knowledge matching with the same deterministic draw source
/// used by normal prompt compilation.
pub fn match_knowledge(
    input: &knowledge::KnowledgeInput,
    environment: &template::TemplateEnvironment,
) -> Result<Vec<knowledge::KnowledgeMatch>, Error> {
    let mut state = template::TemplateState::new(environment)?;
    knowledge::match_knowledge(input, || state.draw(100).map(|value| value as u32))
}
