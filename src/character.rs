use serde::{Deserialize, Serialize};

use crate::{Block, BlockKind, Placement, Position, Role, Source};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Speaker {
    pub name: String,
    pub card: Option<Card>,
}

impl Default for Speaker {
    fn default() -> Self {
        Self {
            name: "Assistant".into(),
            card: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub source: Source,
    pub name: String,
    #[serde(default)]
    pub display_version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub personality: String,
    #[serde(default)]
    pub scenario: String,
    #[serde(default)]
    pub examples: String,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub post_history: String,
    #[serde(default)]
    pub first_message: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub depth_prompt: Option<DepthPrompt>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DepthPrompt {
    pub text: String,
    pub depth: u32,
    pub role: Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardField {
    Description,
    Personality,
    Scenario,
    Examples,
}

impl CardField {
    pub(crate) fn from_kind(kind: BlockKind) -> Option<Self> {
        match kind {
            BlockKind::CharacterDescription => Some(Self::Description),
            BlockKind::CharacterPersonality => Some(Self::Personality),
            BlockKind::CharacterScenario => Some(Self::Scenario),
            BlockKind::Examples => Some(Self::Examples),
            _ => None,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Description => "description",
            Self::Personality => "personality",
            Self::Scenario => "scenario",
            Self::Examples => "examples",
        }
    }

    pub(crate) fn body(self, card: &Card) -> &str {
        match self {
            Self::Description => &card.description,
            Self::Personality => &card.personality,
            Self::Scenario => &card.scenario,
            Self::Examples => &card.examples,
        }
    }

    pub(crate) fn template(self, card: &Card) -> Option<String> {
        let body = self.body(card).trim();
        (!body.is_empty()).then(|| self.labeled(body))
    }

    pub(crate) fn labeled(self, body: &str) -> String {
        let heading = match self {
            Self::Description => "Description:",
            Self::Personality => "Personality:",
            Self::Scenario => "Scenario:",
            Self::Examples => "Example dialogue:",
        };
        format!("{heading}\n{body}")
    }
}

/// A field from an already authorized skill. Compilation cannot activate it
/// or give it executable tools. The caller supplies the actual emission slot.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CardProjection {
    pub id: String,
    pub source: Source,
    pub card: Source,
    pub field: CardField,
    /// Raw field text before template expansion or message labels.
    pub text: String,
    pub position: Position,
}

pub(crate) fn group_block(card: &Card) -> Block {
    let mut parts = vec![format!("Group participant: {}", card.name)];
    for field in [
        CardField::Description,
        CardField::Personality,
        CardField::Scenario,
    ] {
        parts.extend(field.template(card));
    }
    Block {
        id: format!("group:{}:context", card.source.resource_id),
        source: card.source.clone(),
        kind: BlockKind::Identity,
        template: parts.join("\n\n"),
        placement: Placement::BeforeHistory,
        sort_order: -1,
        required: true,
        locked: true,
        ..Block::default()
    }
}
