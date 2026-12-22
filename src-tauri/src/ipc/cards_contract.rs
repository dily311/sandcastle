//! Story cards: tags in a message that are drawn as more than text.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CardNodeKindV1 {
    /// `text` is Markdown. Everything outside a card is one of these too.
    Markdown,
    /// `tone`.
    Box,
    /// `align`.
    Row,
    /// `bold`, `italic`, `muted`, `size`, `align`.
    Text,
    /// `label` names an image of the character. `alt`.
    Image,
    /// `tone`.
    Badge,
    /// `value`, `max`, `label`, `tone`. The numbers are checked.
    Bar,
    Divider,
    /// Pressing it sends `text`.
    Choice,
    /// What one person says, in `children`. `personId`, `name`, and `mood`, which may name an image of them.
    Speech,
}

/// `props` hold only the names listed for the kind. Their values come from the model, so map
/// known ones to styles and never use one as CSS, a class, or an address.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardNodeV1 {
    pub kind: CardNodeKindV1,
    pub text: String,
    pub props: BTreeMap<String, String>,
    pub children: Vec<CardNodeV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenderCardsInputV1 {
    pub story_id: String,
    /// Up to 200 messages, after the display regexes.
    pub texts: Vec<String>,
    /// The texts are still being written. Open tags are drawn as far as they go.
    pub streaming: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenderedEntryInputV1 {
    pub text: String,
    /// The model wrote it, or a character says it.
    pub from_model: bool,
    /// How many entries come after it.
    pub depth: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenderEntriesInputV1 {
    pub story_id: String,
    /// Up to 200 entries as they are stored.
    pub entries: Vec<RenderedEntryInputV1>,
    /// The texts are still being written. Open tags are drawn as far as they go.
    pub streaming: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActiveCardV1 {
    /// The library item. Absent for a built-in card.
    pub item_id: Option<String>,
    pub tag: String,
    /// The `dataJson` of a `story_card` library item.
    pub data_json: String,
}
