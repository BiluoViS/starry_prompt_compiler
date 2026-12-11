use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use serde::{Deserialize, Serialize};

use crate::{
    Card, CardField, CardProjection, Error, Speaker, character,
    knowledge::{
        KnowledgeInput, LoreAccess, ScanSource, match_knowledge, validate_knowledge_sources,
    },
    regex::{self, Names, Target},
    template::{TemplateContext, TemplateEnvironment, TemplateState},
};

const MAX_SOURCE_TEXT: usize = 8 * 1024 * 1024;
const MAX_FROZEN_TEXT: usize = 8 * 1024 * 1024;
const MAX_BLOCKS: usize = 4096;
const MAX_EMISSIONS: usize = 8192;

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub resource_id: String,
    pub revision: String,
}

impl Source {
    fn validate(&self) -> Result<(), Error> {
        if self.resource_id.trim().is_empty() || self.revision.trim().is_empty() {
            return Err(Error::InvalidInput("source_revision_required"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    #[default]
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Required,
    High,
    #[default]
    Normal,
    Low,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    #[default]
    Custom,
    Identity,
    SystemPrompt,
    CharacterDescription,
    CharacterPersonality,
    CharacterScenario,
    Examples,
    PostHistory,
    Marker,
}

impl BlockKind {
    fn slot(self) -> Option<&'static str> {
        match self {
            Self::SystemPrompt => Some("systemPrompt"),
            Self::CharacterDescription => Some("characterDescription"),
            Self::CharacterPersonality => Some("characterPersonality"),
            Self::CharacterScenario => Some("characterScenario"),
            Self::Examples => Some("exampleMessages"),
            Self::PostHistory => Some("postHistoryInstructions"),
            _ => None,
        }
    }
}

/// Placement constraints for source templates. `Profile` follows the
/// template's declared order relative to the enabled history marker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    #[default]
    Profile,
    BeforeHistory,
    AfterHistory,
    Before {
        anchor: String,
    },
    After {
        anchor: String,
    },
    /// An authored profile slot sits before a later marker and after an
    /// earlier (or absent) marker. This choice needs the complete profile.
    Relative {
        anchor: String,
    },
    Depth {
        depth: u32,
    },
    Outlet {
        name: String,
    },
    Tail,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct KnowledgeOutput {
    pub role: Role,
    pub placement: Placement,
    pub tier: Tier,
    pub priority: i32,
    pub exempt: bool,
}

impl Default for KnowledgeOutput {
    fn default() -> Self {
        Self {
            role: Role::System,
            placement: Placement::Before {
                anchor: "systemPrompt".into(),
            },
            tier: Tier::Normal,
            priority: 0,
            exempt: false,
        }
    }
}

/// Ordering within a position is represented by `Emission.sequence`; the
/// runtime interprets depth using actual message slots after compaction.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Position {
    BeforeHistory,
    Depth { depth: u32 },
    AfterHistory,
    Tail,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: String,
    pub source: Source,
    #[serde(default)]
    pub kind: BlockKind,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub placement: Placement,
    #[serde(default)]
    pub additional_placements: Vec<Placement>,
    pub marker: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    pub injection_order: Option<i32>,
    #[serde(default)]
    pub generation_triggers: Vec<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub forbid_override: bool,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub tier: Tier,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            id: String::new(),
            source: Source::default(),
            kind: BlockKind::Custom,
            template: String::new(),
            role: Role::System,
            placement: Placement::Profile,
            additional_placements: vec![],
            marker: None,
            sort_order: 0,
            injection_order: None,
            generation_triggers: vec![],
            disabled: false,
            locked: false,
            forbid_override: false,
            required: false,
            tier: Tier::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonaPosition {
    InSystemPrompt,
    #[default]
    BeforeCharacter,
    AfterCharacter,
    BeforeAuthorNote,
    AfterAuthorNote,
    Depth,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Persona {
    pub source: Source,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub position: PersonaPosition,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub system_override: String,
    #[serde(default)]
    pub post_history_override: String,
}

/// A periodic template applies to roles and assistants alike.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Periodic {
    pub block: Block,
    pub interval: usize,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Overlay {
    pub block_ids: BTreeSet<String>,
    pub resource_ids: BTreeSet<String>,
}

impl Overlay {
    fn blocks(&self, block: &Block) -> bool {
        self.block_ids.contains(&block.id) || self.resource_ids.contains(&block.source.resource_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BudgetGroup {
    pub id: String,
    pub exempt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Equivalence {
    pub source: Source,
    /// Opaque, namespaced equality key. Consumers do not parse it.
    pub key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Profile,
    Identity,
    Card,
    Persona,
    Periodic,
    Knowledge,
    Skill,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub id: String,
    pub source: Source,
    pub source_kind: SourceKind,
    pub body: String,
    pub role: Role,
    pub tier: Tier,
    pub priority: i32,
    pub budget_group: Option<BudgetGroup>,
    pub equivalent_to: Vec<Equivalence>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Emission {
    pub unit_id: String,
    pub position: Position,
    pub sequence: usize,
    pub outlet: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    BlockDisabled,
    SessionDisableOverlay,
    CharacterDisableOverlay,
    GenerationTriggerMismatch,
    MissingOutletAnchor,
    LockedOrForbidOverride,
    PersonaSystemPromptOverride,
    PersonaDescriptionInSystemPrompt,
    PersonaPostHistoryOverride,
    InvalidRegex,
    EmptyExpansion,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub id: String,
    pub reason: Reason,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Frozen {
    pub binding: Binding,
    pub units: Vec<Unit>,
    pub emissions: Vec<Emission>,
    pub diagnostics: Vec<Diagnostic>,
    pub input: String,
    /// Only message IDs whose content changed; this never repeats the scan history.
    pub history_replacements: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryText {
    pub id: String,
    pub role: Role,
    pub text: String,
    pub depth: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub operation_id: String,
    pub topic_id: String,
    pub branch_revision: u64,
    pub history_watermark: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GroupMember {
    pub card: Card,
    #[serde(default)]
    pub book_ids: BTreeSet<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CompileInput {
    pub binding: Binding,
    pub current_input: String,
    pub speaker: Speaker,
    pub persona: Option<Persona>,
    pub environment: TemplateEnvironment,
    #[serde(default)]
    pub history: Vec<HistoryText>,
    /// Number of retained transcript entries, including entries never scanned.
    pub history_positions: Option<usize>,
    #[serde(default)]
    pub idle_minutes: i64,
    #[serde(default)]
    pub blocks: Vec<Block>,
    #[serde(default)]
    pub periodic: Vec<Periodic>,
    #[serde(default)]
    pub generation: String,
    #[serde(default)]
    pub editing: bool,
    #[serde(default)]
    pub session_overlay: Overlay,
    #[serde(default)]
    pub character_overlay: Overlay,
    #[serde(default)]
    pub regex: regex::Rules,
    #[serde(default)]
    pub knowledge: KnowledgeInput,
    #[serde(default)]
    pub speaker_book_ids: Option<BTreeSet<String>>,
    #[serde(default)]
    pub personal_book_ids: BTreeSet<String>,
    #[serde(default)]
    pub group: Vec<GroupMember>,
    #[serde(default)]
    pub projections: Vec<CardProjection>,
}

#[derive(Debug, Clone)]
struct Template {
    block: Block,
    original: String,
    card_label: Option<CardField>,
    kind: SourceKind,
    tier: Tier,
    priority: i32,
    group: Option<BudgetGroup>,
    equivalent: Vec<Equivalence>,
}

impl Template {
    fn new(mut block: Block, mut kind: SourceKind, card: Option<&Card>) -> Self {
        let mut equivalent = vec![];
        let mut card_label = None;
        let tier = match block.kind {
            BlockKind::SystemPrompt | BlockKind::Identity => Tier::Required,
            BlockKind::PostHistory if block.tier == Tier::Normal => Tier::High,
            _ if block.required => Tier::Required,
            _ => block.tier,
        };
        let mut tier = tier;
        if block.template.is_empty()
            && let Some(card) = card
        {
            let field = CardField::from_kind(block.kind);
            let card_body = field
                .and_then(|field| {
                    let body = field.body(card).trim();
                    (!body.is_empty()).then(|| body.to_owned())
                })
                .or_else(|| {
                    let text = match block.kind {
                        BlockKind::SystemPrompt => &card.system_prompt,
                        BlockKind::PostHistory => &card.post_history,
                        _ => return None,
                    };
                    (!text.is_empty()).then(|| text.to_owned())
                });
            if let Some(body) = card_body {
                block.template = body;
                block.source = card.source.clone();
                kind = SourceKind::Card;
                if let Some(field) = field {
                    card_label = Some(field);
                    equivalent.push(card_equivalence(&card.source, field));
                    if field != CardField::Examples {
                        tier = Tier::Required;
                    }
                }
            }
        }
        Self {
            original: block.template.clone(),
            block,
            card_label,
            kind,
            tier,
            priority: 0,
            group: None,
            equivalent,
        }
    }

    fn marker(&self) -> Option<&str> {
        self.block.marker.as_deref().or(self.block.kind.slot())
    }

    fn injection_order(&self) -> i32 {
        self.block.injection_order.unwrap_or(self.block.sort_order)
    }
}

fn card_equivalence(source: &Source, field: CardField) -> Equivalence {
    Equivalence {
        source: source.clone(),
        key: format!("card:{}", field.key()),
    }
}

fn projection_template(projection: CardProjection, card: Option<&Card>) -> Result<Template, Error> {
    projection.source.validate()?;
    let card = card
        .filter(|card| card.source == projection.card)
        .ok_or(Error::InvalidInput("projection_source_mismatch"))?;
    let text = projection.text.trim();
    let equivalent = !text.is_empty() && text == projection.field.body(card).trim();
    let mut template = Template::new(
        Block {
            id: projection.id,
            source: projection.source,
            template: text.to_owned(),
            role: Role::User,
            placement: match projection.position {
                Position::BeforeHistory => Placement::BeforeHistory,
                Position::AfterHistory => Placement::AfterHistory,
                Position::Depth { depth } => Placement::Depth { depth },
                Position::Tail => Placement::Tail,
            },
            ..Block::default()
        },
        SourceKind::Skill,
        None,
    );
    template.card_label = Some(projection.field);
    if equivalent {
        template
            .equivalent
            .push(card_equivalence(&card.source, projection.field));
    }
    Ok(template)
}

fn matches_trigger(triggers: &[String], generation: &str) -> bool {
    const CHAT: [&str; 6] = [
        "chat",
        "chat_completion",
        "chat-completion",
        "chatcompletion",
        "completion",
        "default",
    ];
    let mode = if generation.trim().is_empty() {
        "chat".into()
    } else {
        generation.trim().to_ascii_lowercase()
    };
    let mut triggers = triggers
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .peekable();
    triggers.peek().is_none()
        || triggers.any(|item| {
            let item = item.to_ascii_lowercase();
            item == mode || (CHAT.contains(&mode.as_str()) && CHAT.contains(&item.as_str()))
        })
}

fn add_persona(
    templates: &mut Vec<Template>,
    persona: &Persona,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let overrides = [
        (
            BlockKind::SystemPrompt,
            &persona.system_override,
            Reason::PersonaSystemPromptOverride,
        ),
        (
            BlockKind::PostHistory,
            &persona.post_history_override,
            Reason::PersonaPostHistoryOverride,
        ),
    ];
    let prefix = format!("persona:{}", persona.source.resource_id);
    for (kind, text, reason) in overrides {
        if !text.trim().is_empty()
            && let Some(target) = templates
                .iter_mut()
                .find(|template| template.block.kind == kind)
        {
            let protected = target.block.locked || target.block.forbid_override;
            diagnostics.push(Diagnostic {
                id: format!("{prefix}:{}", kind.slot().unwrap_or_default()),
                reason: if protected {
                    Reason::LockedOrForbidOverride
                } else {
                    reason
                },
                target: Some(target.block.id.clone()),
            });
            if !protected {
                target.block.template = text.trim().into();
                target.block.source = persona.source.clone();
                target.kind = SourceKind::Persona;
                target.equivalent.clear();
            }
        }
    }
    let mut block = Block {
        id: prefix,
        source: persona.source.clone(),
        role: persona.role,
        marker: Some("persona".into()),
        sort_order: 1_000,
        ..Block::default()
    };
    block.placement = match persona.position {
        PersonaPosition::InSystemPrompt => {
            if persona.description.trim().is_empty() || !persona.system_override.trim().is_empty() {
                return;
            }
            let Some(system) = templates
                .iter()
                .find(|item| item.block.kind == BlockKind::SystemPrompt)
            else {
                return;
            };
            let protected = system.block.locked || system.block.forbid_override;
            diagnostics.push(Diagnostic {
                id: format!("{}:inSystemPrompt", block.id),
                reason: if protected {
                    Reason::LockedOrForbidOverride
                } else {
                    Reason::PersonaDescriptionInSystemPrompt
                },
                target: Some(system.block.id.clone()),
            });
            if protected {
                return;
            }
            block.id.push_str(":inSystemPrompt");
            block.role = system.block.role;
            block.template = format!("User persona:\n{}", persona.description.trim());
            block.sort_order = system.block.sort_order;
            block.tier = system.tier;
            templates.push(Template::new(
                Block {
                    placement: Placement::After {
                        anchor: system.marker().unwrap_or("systemPrompt").into(),
                    },
                    ..block
                },
                SourceKind::Persona,
                None,
            ));
            return;
        }
        PersonaPosition::BeforeCharacter => Placement::Before {
            anchor: "characterDescription".into(),
        },
        PersonaPosition::AfterCharacter => Placement::After {
            anchor: "characterDescription".into(),
        },
        PersonaPosition::BeforeAuthorNote => {
            block.sort_order = 1099;
            Placement::Before {
                anchor: "authorNote".into(),
            }
        }
        PersonaPosition::AfterAuthorNote => {
            block.sort_order = 1101;
            Placement::After {
                anchor: "authorNote".into(),
            }
        }
        PersonaPosition::Depth => {
            block.injection_order = Some(0);
            Placement::Depth {
                depth: persona.depth,
            }
        }
    };
    let mut content = Vec::new();
    if !persona.name.is_empty() {
        content.push(format!("The user is {}.", persona.name));
    }
    if !persona.description.trim().is_empty() {
        content.push(format!(
            "User description: {}",
            persona.description.trim_end()
        ));
    }
    if !content.is_empty() {
        block.template = content.join("\n");
        templates.push(Template::new(block, SourceKind::Persona, None));
    }
}

#[derive(Clone)]
struct Route<'a> {
    index: Option<usize>,
    marker: Option<&'a str>,
    anchor: Option<&'a str>,
    after: bool,
    position: Option<Position>,
    outlet: Option<&'a str>,
}

fn routes<'a>(
    templates: &'a [Template],
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<Vec<Route<'a>>, Error> {
    let mut scaffold = Vec::new();
    let mut anchored = Vec::new();
    let mut outlets = Vec::new();
    let mut depth = Vec::new();
    let mut tail = Vec::new();
    let mut anchor_names = BTreeSet::new();
    let history_order = templates
        .iter()
        .filter(|t| t.block.kind == BlockKind::Marker && t.marker() == Some("history"))
        .map(|t| (t.block.sort_order, t.block.id.as_str()))
        .min();
    for (index, template) in templates.iter().enumerate() {
        let marker = template.marker().filter(|name| !name.is_empty());
        if template.block.kind == BlockKind::Marker
            && !template.block.additional_placements.is_empty()
        {
            return Err(Error::InvalidInput("marker_cannot_emit"));
        }
        if template.block.kind == BlockKind::Marker
            && (marker.is_none() || !matches!(template.block.placement, Placement::Profile))
        {
            return Err(Error::InvalidInput("invalid_marker"));
        }
        if let Some(name) = marker {
            anchor_names.insert(name);
        }
        for (ordinal, placement) in std::iter::once(&template.block.placement)
            .chain(&template.block.additional_placements)
            .enumerate()
        {
            let mut route = Route {
                index: Some(index),
                marker: (ordinal == 0).then_some(marker).flatten(),
                anchor: None,
                after: false,
                position: None,
                outlet: None,
            };
            match placement {
                // Keep the authored order of a post instruction already on the
                // correct side of history (including intervening empty outlets).
                Placement::Profile | Placement::AfterHistory
                    if ordinal == 0
                        && template.block.kind == BlockKind::PostHistory
                        && history_order.is_some_and(|h| {
                            h < (template.block.sort_order, template.block.id.as_str())
                        }) =>
                {
                    scaffold.push(route);
                }
                Placement::Profile if template.block.kind == BlockKind::PostHistory => {
                    route.anchor = Some("history");
                    route.after = true;
                    anchored.push(route);
                }
                Placement::Profile => scaffold.push(route),
                Placement::Depth { depth: offset } => {
                    route.position = Some(Position::Depth { depth: *offset });
                    depth.push(route);
                }
                Placement::Tail => {
                    route.position = Some(Position::Tail);
                    tail.push(route);
                }
                Placement::Outlet { name } => {
                    route.outlet = Some(name);
                    outlets.push(route);
                }
                Placement::BeforeHistory | Placement::AfterHistory => {
                    route.anchor = Some("history");
                    route.after = placement == &Placement::AfterHistory;
                    anchored.push(route);
                }
                Placement::Before { anchor } | Placement::After { anchor } => {
                    route.anchor = Some(anchor.trim());
                    route.after = matches!(placement, Placement::After { .. });
                    anchored.push(route);
                }
                Placement::Relative { anchor } => {
                    route.anchor = Some(anchor.trim());
                    route.after = templates
                        .iter()
                        .rfind(|item| {
                            item.block.kind == BlockKind::Marker && item.marker() == route.anchor
                        })
                        .is_none_or(|item| template.block.sort_order >= item.block.sort_order);
                    anchored.push(route);
                }
            }
        }
    }
    let item = |route: &Route<'_>| &templates[route.index.expect("route from a source")];
    scaffold.sort_by(|a, b| {
        let (a, b) = (item(a), item(b));
        (a.block.sort_order, &a.block.id).cmp(&(b.block.sort_order, &b.block.id))
    });
    let synthetic = |marker| Route {
        index: None,
        marker: Some(marker),
        anchor: None,
        after: false,
        position: None,
        outlet: None,
    };
    let is_history = |route: &Route<'_>| route.marker == Some("history");
    if !scaffold.iter().any(is_history) {
        scaffold.push(synthetic("history"));
    }
    if anchored
        .iter()
        .any(|route| route.anchor == Some("authorNote"))
        && !scaffold
            .iter()
            .any(|route| route.marker == Some("authorNote"))
        && !anchor_names.contains("authorNote")
    {
        let index = scaffold
            .iter()
            .position(is_history)
            .unwrap_or(scaffold.len());
        scaffold.insert(index, synthetic("authorNote"));
    }
    // Group relative moves by side and anchor, sorting within that group by
    // injection order. This keeps the cross-anchor ordering total.
    anchored.sort_by(|a, b| {
        (item(a).block.sort_order, &item(a).block.id)
            .cmp(&(item(b).block.sort_order, &item(b).block.id))
    });
    let mut by_anchor: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut group_order = Vec::new();
    for route in anchored {
        let group = (route.anchor, route.after);
        if !by_anchor.contains_key(&group) {
            group_order.push(group);
        }
        by_anchor.entry(group).or_default().push(route);
    }
    for group in group_order {
        let mut entries = by_anchor.remove(&group).unwrap_or_default();
        entries.sort_by_key(|route| item(route).injection_order());
        for mut route in entries {
            let unit = item(&route);
            let requested = route.anchor;
            let mut resolved =
                requested.filter(|name| scaffold.iter().any(|item| item.marker == Some(*name)));
            if resolved.is_none() {
                // A later history-anchored note must not put its top insert
                // above the system scaffold while the note is still pending.
                resolved = if requested == Some("authorNote") && !route.after {
                    Some("history")
                } else {
                    ["systemPrompt", "history"]
                        .into_iter()
                        .find(|name| scaffold.iter().any(|item| item.marker == Some(*name)))
                };
                if unit.kind == SourceKind::Persona
                    && requested == Some("characterDescription")
                    && resolved == Some("systemPrompt")
                {
                    route.after = true;
                }
            }
            let index = if route.after {
                scaffold
                    .iter()
                    .rposition(|item| item.marker == resolved && resolved.is_some())
                    .map_or(scaffold.len(), |index| index + 1)
            } else {
                scaffold
                    .iter()
                    .position(|item| item.marker == resolved && resolved.is_some())
                    .unwrap_or(0)
            };
            let mut index = index;
            if route.after {
                while index < scaffold.len()
                    && scaffold[index].anchor == resolved
                    && scaffold[index].after
                {
                    index += 1;
                }
            }
            route.anchor = resolved;
            scaffold.insert(index, route);
        }
    }
    outlets.sort_by_key(|route| {
        (
            item(route).injection_order(),
            item(route).block.sort_order,
            &item(route).block.id,
        )
    });
    let is_marker = |route: &Route<'_>| {
        route
            .index
            .is_none_or(|_| item(route).block.kind == BlockKind::Marker)
    };
    let explicit_anchors: BTreeSet<_> = scaffold
        .iter()
        .filter(|route| is_marker(route))
        .filter_map(|route| route.marker)
        .collect();
    for route in &outlets {
        if !scaffold.iter().any(|node| node.marker == route.outlet) {
            diagnostics.push(Diagnostic {
                id: item(route).block.id.clone(),
                reason: Reason::MissingOutletAnchor,
                target: route.outlet.map(str::to_owned),
            });
        }
    }
    let mut result = Vec::new();
    let mut used_scaffold_anchors = BTreeSet::new();
    let mut after_history = false;
    for mut route in scaffold {
        after_history |= is_history(&route);
        let position = if after_history {
            Position::AfterHistory
        } else {
            Position::BeforeHistory
        };
        let marker = route.marker;
        let marker_only = is_marker(&route);
        if !marker_only {
            route.position = Some(position.clone());
            result.push(route);
        }
        // Preserve explicit marker placement when a content block shares its name.
        if let Some(marker) = marker
            && (marker_only
                || (!explicit_anchors.contains(marker) && used_scaffold_anchors.insert(marker)))
        {
            result.extend(
                outlets
                    .iter()
                    .filter(|outlet| outlet.outlet == Some(marker))
                    .cloned()
                    .map(|mut outlet| {
                        outlet.position = Some(position.clone());
                        outlet
                    }),
            );
        }
    }
    depth.sort_by_key(|route| {
        (
            route.position.clone(),
            Reverse(item(route).injection_order()),
            item(route).block.role,
            item(route).block.sort_order,
        )
    });
    result.extend(depth);
    tail.sort_by_key(|route| (item(route).block.sort_order, item(route).injection_order()));
    result.extend(tail);
    Ok(result)
}

/// Compile one operation against a fixed branch watermark. Neither this
/// function nor any of the narrow preview entries can initialize a run.
pub fn compile(input: &CompileInput) -> Result<Frozen, Error> {
    validate_input(input)?;
    let mut state = TemplateState::new(&input.environment)?;
    let mut regex_engine = regex::Engine::default();
    let mut diagnostics = Vec::new();
    let mut context = turn_context(input);
    let card = input.speaker.card.as_ref();
    let mut templates: Vec<_> = input
        .blocks
        .iter()
        .cloned()
        .map(|block| {
            let kind = if block.kind == BlockKind::Identity {
                SourceKind::Identity
            } else {
                SourceKind::Profile
            };
            Template::new(block, kind, card)
        })
        .collect();
    for member in &input.group {
        if card.is_none_or(|speaker| speaker.source.resource_id != member.card.source.resource_id) {
            templates.push(Template::new(
                character::group_block(&member.card),
                SourceKind::Card,
                None,
            ));
        }
    }
    for rule in &input.periodic {
        if input
            .history_positions
            .unwrap_or(input.history.len())
            .saturating_add(1)
            .is_multiple_of(rule.interval.max(1))
        {
            templates.push(Template::new(
                rule.block.clone(),
                SourceKind::Periodic,
                None,
            ));
        }
    }
    if let Some(card) = card
        && let Some(depth) = &card.depth_prompt
        && !depth.text.trim().is_empty()
    {
        templates.push(Template::new(
            Block {
                id: format!("character_depth_prompt:{}", card.source.resource_id),
                source: card.source.clone(),
                template: depth.text.clone(),
                role: depth.role,
                placement: Placement::Depth { depth: depth.depth },
                sort_order: 1300,
                injection_order: Some(2),
                ..Block::default()
            },
            SourceKind::Card,
            None,
        ));
    }
    templates.extend(knowledge_templates(input, &mut state)?);
    // Protect filters and override target selection before any template runs.
    templates.retain(|item| {
        let block = &item.block;
        let reason = if block.disabled {
            Some(Reason::BlockDisabled)
        } else if input.session_overlay.blocks(block) {
            Some(Reason::SessionDisableOverlay)
        } else if input.character_overlay.blocks(block) {
            Some(Reason::CharacterDisableOverlay)
        } else if !matches_trigger(&block.generation_triggers, &input.generation) {
            Some(Reason::GenerationTriggerMismatch)
        } else {
            None
        };
        if let Some(reason) = reason {
            diagnostics.push(Diagnostic {
                id: block.id.clone(),
                reason,
                target: None,
            });
        }
        reason.is_none()
    });
    templates.sort_by(|first, second| {
        (first.block.sort_order, &first.block.id).cmp(&(second.block.sort_order, &second.block.id))
    });
    if let Some(persona) = &input.persona {
        add_persona(&mut templates, persona, &mut diagnostics);
    }
    for projection in &input.projections {
        templates.push(projection_template(projection.clone(), card)?);
    }
    let mut ids = BTreeSet::new();
    let mut placements = 0usize;
    for template in &templates {
        let block = &template.block;
        block.source.validate()?;
        if block.id.trim().is_empty() || !ids.insert(block.id.as_str()) {
            return Err(Error::InvalidInput("duplicate_or_empty_block_id"));
        }
        placements = placements.saturating_add(1 + block.additional_placements.len());
    }
    if templates.len() > MAX_BLOCKS || placements > MAX_EMISSIONS {
        return Err(Error::Limit("prompt_output_count"));
    }

    let routes = routes(&templates, &mut diagnostics)?;
    let mut frozen = Frozen {
        binding: input.binding.clone(),
        units: vec![],
        emissions: vec![],
        diagnostics,
        input: String::new(),
        history_replacements: BTreeMap::new(),
    };
    let mut evaluated: BTreeMap<_, Option<usize>> = BTreeMap::new();
    // Authorized projections of the same authored field share the frozen
    // expansion, including an intentionally empty expansion.
    let mut shared_fields: BTreeMap<_, String> = BTreeMap::new();
    let mut frozen_bytes = 0usize;
    for route in routes {
        let index = route.index.expect("emission has source");
        let template = &templates[index];
        let block = &template.block;
        let unit = if let Some(unit) = evaluated.get(&index) {
            *unit
        } else {
            let mut body = String::new();
            if !block.template.trim().is_empty() {
                let reusable = if matches!(template.kind, SourceKind::Card | SourceKind::Skill)
                    && template.equivalent.len() == 1
                {
                    template.equivalent.first()
                } else {
                    None
                };
                if let Some(body_already_frozen) = reusable.and_then(|key| shared_fields.get(key)) {
                    body = body_already_frozen.clone();
                } else {
                    context.original_prompt.clone_from(&template.original);
                    body = state.expand(block.template.trim(), &context)?;
                    if let Some(key) = reusable {
                        shared_fields.insert(key.clone(), body.clone());
                    }
                }
                if let Some(field) = template.card_label {
                    body = if body.trim().is_empty() {
                        String::new()
                    } else {
                        field.labeled(&body)
                    };
                }
                if template.kind == SourceKind::Knowledge {
                    body = regex_engine.apply(
                        &input.regex,
                        &body,
                        names_from(&context),
                        Target {
                            placement: regex::Placement::WorldInfo,
                            prompt: true,
                            display: false,
                            edit: false,
                            depth: match &block.placement {
                                Placement::Depth { depth } => {
                                    Some((*depth).try_into().unwrap_or(i32::MAX))
                                }
                                _ => None,
                            },
                        },
                        |rule| invalid_regex(&mut frozen.diagnostics, rule, &block.id),
                    )?;
                }
            }
            let row = if body.is_empty() {
                frozen.diagnostics.push(Diagnostic {
                    id: block.id.clone(),
                    reason: Reason::EmptyExpansion,
                    target: None,
                });
                None
            } else {
                frozen_bytes = add_text_size(frozen_bytes, body.len(), MAX_FROZEN_TEXT)?;
                let position = frozen.units.len();
                frozen.units.push(Unit {
                    id: block.id.clone(),
                    source: block.source.clone(),
                    source_kind: template.kind,
                    body,
                    role: block.role,
                    tier: template.tier,
                    priority: template.priority,
                    budget_group: template.group.clone(),
                    equivalent_to: template.equivalent.clone(),
                });
                Some(position)
            };
            evaluated.insert(index, row);
            row
        };
        if let Some(unit) = unit {
            frozen.emissions.push(Emission {
                unit_id: frozen.units[unit].id.clone(),
                position: route.position.expect("emission has position"),
                sequence: frozen.emissions.len(),
                outlet: route.outlet.map(str::to_owned),
            });
        }
    }
    frozen.input = regex_engine.apply(
        &input.regex,
        &input.current_input,
        names_from(&context),
        Target {
            placement: regex::Placement::UserInput,
            prompt: true,
            display: false,
            edit: input.editing,
            depth: None,
        },
        |rule| invalid_regex(&mut frozen.diagnostics, rule, "current_input"),
    )?;
    frozen_bytes = add_text_size(frozen_bytes, frozen.input.len(), MAX_FROZEN_TEXT)?;
    for message in &input.history {
        let Some(placement) = (match message.role {
            Role::System => None,
            Role::User => Some(regex::Placement::UserInput),
            Role::Assistant => Some(regex::Placement::AiOutput),
        }) else {
            continue;
        };
        let result = regex_engine.apply(
            &input.regex,
            &message.text,
            names_from(&context),
            Target {
                placement,
                prompt: true,
                display: false,
                edit: false,
                depth: Some(message.depth),
            },
            |rule| invalid_regex(&mut frozen.diagnostics, rule, &message.id),
        )?;
        if result != message.text {
            frozen_bytes = add_text_size(frozen_bytes, result.len(), MAX_FROZEN_TEXT)?;
            frozen
                .history_replacements
                .insert(message.id.clone(), result);
        }
    }
    Ok(frozen)
}

fn invalid_regex(diagnostics: &mut Vec<Diagnostic>, rule: &str, target: &str) {
    diagnostics.push(Diagnostic {
        id: rule.into(),
        reason: Reason::InvalidRegex,
        target: Some(target.into()),
    });
}

fn names_from(context: &TemplateContext) -> Names<'_> {
    Names {
        character: Some(&context.character_name),
        user: Some(&context.user_name),
    }
}

fn validate_input(input: &CompileInput) -> Result<(), Error> {
    if input.binding.operation_id.trim().is_empty() || input.binding.topic_id.trim().is_empty() {
        return Err(Error::InvalidInput("operation_and_topic_required"));
    }
    if input.group.len() > 16
        || input.history.len() > MAX_BLOCKS
        || input.blocks.len() + input.periodic.len() + input.projections.len() > MAX_BLOCKS
        || input.regex.rules.len() > 512
    {
        return Err(Error::Limit("prompt_input_count"));
    }
    if input
        .history_positions
        .is_some_and(|positions| positions < input.history.len())
    {
        return Err(Error::InvalidInput("invalid_history_positions"));
    }
    let mut id = BTreeSet::new();
    let mut total = add_text_size(0, input.current_input.len(), MAX_SOURCE_TEXT)?;
    for message in &input.history {
        if message.id.trim().is_empty() || !id.insert(message.id.as_str()) || message.depth < 0 {
            return Err(Error::InvalidInput("invalid_history_slot"));
        }
        total = add_text_size(total, message.text.len(), MAX_SOURCE_TEXT)?;
    }
    for block in input
        .blocks
        .iter()
        .chain(input.periodic.iter().map(|p| &p.block))
    {
        block.source.validate()?;
        total = add_text_size(total, block.template.len(), MAX_SOURCE_TEXT)?;
    }
    for projection in &input.projections {
        total = add_text_size(total, projection.text.len(), MAX_SOURCE_TEXT)?;
    }
    for card in input
        .speaker
        .card
        .iter()
        .chain(input.group.iter().map(|member| &member.card))
    {
        card.source.validate()?;
        total = add_text_size(
            total,
            [
                &card.name,
                &card.description,
                &card.personality,
                &card.scenario,
                &card.examples,
                &card.system_prompt,
                &card.post_history,
                &card.first_message,
            ]
            .into_iter()
            .map(String::len)
            .sum(),
            MAX_SOURCE_TEXT,
        )?;
    }
    if let Some(persona) = &input.persona {
        persona.source.validate()?;
        add_text_size(
            total,
            [
                &persona.name,
                &persona.description,
                &persona.system_override,
                &persona.post_history_override,
            ]
            .into_iter()
            .map(String::len)
            .sum(),
            MAX_SOURCE_TEXT,
        )?;
    }
    if !input.knowledge.context.history.is_empty()
        || input.knowledge.context.current_input.is_some()
    {
        return Err(Error::InvalidInput("use_single_branch_history"));
    }
    Ok(())
}

fn add_text_size(total: usize, length: usize, maximum: usize) -> Result<usize, Error> {
    total
        .checked_add(length)
        .filter(|sum| *sum <= maximum)
        .ok_or(Error::Limit("prompt_text_size"))
}

fn base_context(speaker: &Speaker, persona: Option<&Persona>) -> TemplateContext {
    let mut context = TemplateContext {
        character_name: speaker.name.clone(),
        ..TemplateContext::default()
    };
    if let Some(persona) = persona {
        context.user_name = persona.name.clone();
        context.user_description = persona.description.clone();
    }
    if let Some(card) = &speaker.card {
        context.character_name = card.name.clone();
        context.character_description = card.description.clone();
        context.character_personality = card.personality.clone();
        context.character_scenario = card.scenario.clone();
        context.character_first_message = card.first_message.clone();
        context.character_examples = card.examples.clone();
        context.character_system_prompt = card.system_prompt.clone();
        context.character_version = card.display_version.clone();
        context.post_history_instructions = card.post_history.clone();
    }
    context
}

/// Freeze just the substitution names shared by prompt and display regex.
pub fn regex_names(input: &CompileInput) -> (String, String) {
    let context = base_context(&input.speaker, input.persona.as_ref());
    (context.character_name, context.user_name)
}

fn turn_context(input: &CompileInput) -> TemplateContext {
    let mut context = base_context(&input.speaker, input.persona.as_ref());
    context.chat_id = input.binding.topic_id.clone();
    context.current_input = input.current_input.clone();
    context.message_count = input.history.len() as u64;
    context.idle_duration = input.idle_minutes;
    if let Some(message) = input.history.last() {
        context.last_message = message.text.clone();
    }
    for message in input.history.iter().rev() {
        match message.role {
            Role::User if context.last_user_message.is_empty() => {
                context.last_user_message = message.text.clone()
            }
            Role::Assistant if context.last_character_message.is_empty() => {
                context.last_character_message = message.text.clone()
            }
            _ => {}
        }
        if !context.last_user_message.is_empty() && !context.last_character_message.is_empty() {
            break;
        }
    }
    context
}

/// Expand a caller-selected greeting from its fixed role card. Creating and
/// committing the associated topic is the caller's responsibility.
pub fn opening(
    text: &str,
    speaker: &Speaker,
    persona: Option<&Persona>,
    topic_id: &str,
    environment: &TemplateEnvironment,
) -> Result<String, Error> {
    speaker
        .card
        .as_ref()
        .ok_or(Error::InvalidInput("opening_card_required"))?
        .source
        .validate()?;
    if let Some(persona) = persona {
        persona.source.validate()?;
    }
    let mut context = base_context(speaker, persona);
    context.chat_id = topic_id.into();
    TemplateState::new(environment)?.expand(text, &context)
}

fn knowledge_templates(
    input: &CompileInput,
    state: &mut TemplateState<'_>,
) -> Result<Vec<Template>, Error> {
    validate_knowledge_sources(&input.knowledge.books)?;
    let mut knowledge = input.knowledge.clone();
    knowledge.context.history = input
        .history
        .iter()
        .filter(|msg| msg.role != Role::System)
        .map(|msg| msg.text.clone())
        .collect();
    knowledge.context.current_input = Some(input.current_input.clone());
    knowledge.context.generation_trigger = Some(if input.generation.trim().is_empty() {
        "chat".into()
    } else {
        input.generation.clone()
    });
    apply_knowledge_speaker(&mut knowledge, input.speaker.card.as_ref());
    if let Some(persona) = &input.persona {
        knowledge
            .context
            .source_text
            .insert(ScanSource::PersonaDescription, persona.description.clone());
    }
    if let Some(allowed) = &input.speaker_book_ids {
        knowledge.books.retain(|book| allowed.contains(&book.id));
    }
    let mut hits = match_knowledge(&knowledge, || state.draw(100).map(|value| value as u32))?;
    let mut seen: BTreeSet<_> = hits
        .iter()
        .map(|hit| (hit.book_id.clone(), hit.entry_id.clone()))
        .collect();
    for member in &input.group {
        if member.book_ids.is_empty()
            || input
                .speaker
                .card
                .as_ref()
                .is_some_and(|card| card.source.resource_id == member.card.source.resource_id)
        {
            continue;
        }
        let mut public = KnowledgeInput {
            books: input
                .knowledge
                .books
                .iter()
                .filter(|book| {
                    member.book_ids.contains(&book.id)
                        && !input.personal_book_ids.contains(&book.id)
                })
                .cloned()
                .collect(),
            context: knowledge.context.clone(),
            access: LoreAccess::default(),
            recall: knowledge.recall,
            injected_units: knowledge.injected_units.clone(),
        };
        apply_knowledge_speaker(&mut public, Some(&member.card));
        public.context.source_text.remove(&ScanSource::CreatorNotes);
        public
            .context
            .source_text
            .remove(&ScanSource::CharacterDepthPrompt);
        for book in &mut public.books {
            book.entries.retain(|entry| {
                entry.eligibility.as_ref().is_none_or(|rule| {
                    rule.required_conditions.is_empty()
                        && rule.min_stage == "default"
                        && rule.speaker_scope.iter().any(|scope| scope == "*")
                })
            });
        }
        for hit in match_knowledge(&public, || state.draw(100).map(|value| value as u32))? {
            if seen.insert((hit.book_id.clone(), hit.entry_id.clone())) {
                hits.push(hit);
            }
        }
    }
    let mut templates = Vec::with_capacity(hits.len());
    for (index, matched) in hits.into_iter().enumerate() {
        let book = input
            .knowledge
            .books
            .iter()
            .find(|book| book.id == matched.book_id)
            .ok_or(Error::InvalidInput("knowledge_source_mismatch"))?;
        let entry = book
            .entries
            .iter()
            .find(|entry| entry.id == matched.entry_id)
            .ok_or(Error::InvalidInput("knowledge_source_mismatch"))?;
        let output = &entry.output;
        let label = if entry.comment.is_empty() {
            "World Info"
        } else {
            &entry.comment
        };
        let mut template = Template::new(
            Block {
                id: format!("wi:{}:{}", book.id, entry.id),
                source: Source {
                    resource_id: book.id.clone(),
                    revision: book.revision.clone(),
                },
                template: format!("[{label}]\n{}", entry.text),
                role: output.role,
                placement: output.placement.clone(),
                sort_order: 1200 + index as i32,
                injection_order: Some(
                    entry
                        .insertion_order
                        .try_into()
                        .map_err(|_| Error::InvalidInput("knowledge_insertion_order"))?,
                ),
                tier: output.tier,
                ..Block::default()
            },
            SourceKind::Knowledge,
            None,
        );
        template.priority = output.priority;
        template.group = Some(BudgetGroup {
            id: book.id.clone(),
            exempt: output.exempt,
        });
        template.equivalent = entry
            .projections
            .iter()
            .map(|identity| Equivalence {
                source: Source {
                    resource_id: identity.asset_id.clone(),
                    revision: identity.revision.clone(),
                },
                key: format!(
                    "lore:{}",
                    serde_json::json!([identity.scope, identity.unit_id])
                ),
            })
            .collect();
        templates.push(template);
    }
    Ok(templates)
}

fn apply_knowledge_speaker(input: &mut KnowledgeInput, card: Option<&Card>) {
    input.context.speaker_id = card.map(|card| card.source.resource_id.clone());
    input.context.speaker_tags = card.map(|card| card.tags.clone()).unwrap_or_default();
    for (key, value) in [
        (
            ScanSource::CharacterDescription,
            card.map(|card| &card.description),
        ),
        (
            ScanSource::CharacterPersonality,
            card.map(|card| &card.personality),
        ),
        (ScanSource::Scenario, card.map(|card| &card.scenario)),
        (
            ScanSource::CharacterDepthPrompt,
            card.and_then(|card| card.depth_prompt.as_ref())
                .map(|depth| &depth.text),
        ),
    ] {
        if let Some(value) = value {
            input.context.source_text.insert(key, value.clone());
        } else {
            input.context.source_text.remove(&key);
        }
    }
}
