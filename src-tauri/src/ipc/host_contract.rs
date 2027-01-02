//! Cards that hold a world with its own people, and starting stories.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::phase1_contract::PersonRecordV1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostMemberV1 {
    pub person: PersonRecordV1,
    /// Describes them every time. Otherwise only when their name, an alias, or a key comes up.
    pub always: bool,
    pub keys: Vec<String>,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostV1 {
    pub person_id: String,
    /// In their order. Someone without any is an ordinary character.
    pub cast: Vec<HostMemberV1>,
    pub lorebooks: u32,
    pub regexes: u32,
    pub status_panels: u32,
    pub preset_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostCastUpsertInputV1 {
    pub host_id: String,
    /// Absent adds someone, who also joins the stories of this card.
    pub person_id: Option<String>,
    pub name: String,
    pub card_json: Option<String>,
    pub always: bool,
    pub keys: Vec<String>,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LoreOriginalV1 {
    Disable,
    Delete,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HostCastFromLorebookInputV1 {
    pub host_id: String,
    pub lorebook_id: String,
    pub entry_ids: Vec<String>,
    /// What happens to the entries they are made from.
    pub original: LoreOriginalV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoryStartFromV1 {
    /// A card with its own people.
    Host {
        id: String,
    },
    People {
        ids: Vec<String>,
    },
    /// The setup of a story, with none of what happened in it.
    Story {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryStartInputV1 {
    pub from: StoryStartFromV1,
    pub title: Option<String>,
    pub persona_id: Option<String>,
    /// Absent takes everyone.
    pub cast_ids: Option<Vec<String>>,
    /// Who says the opening. Absent for one told by a card.
    pub opener_id: Option<String>,
    /// The first is told, the others can be swiped to.
    pub openings: Vec<String>,
    /// Added to the metadata of the story.
    pub meta_json: Option<String>,
    /// Lets the people of the story write first.
    pub writes_first: bool,
}
