//! Story cards in effect for a story: the built-in ones and those in the library.

use story_core::{self as s, StoryTransaction as Tx};
use tavern::{self as t, StoryCard};

pub struct Active {
    /// Absent for a built-in card.
    pub item_id: Option<String>,
    pub card: StoryCard,
}

/// One per tag. A library card replaces a more general one with the same tag.
pub fn active(tx: &Tx<'_>, story: &str) -> s::Result<Vec<Active>> {
    let mut found: Vec<_> = t::default_cards().into_iter().map(|card| Active { item_id: None, card }).collect();
    for item in s::library_in_scope(tx, story, "story_card")? {
        let Ok(card) = t::parse_story_card(item.data_json.as_bytes()) else {
            continue;
        };
        let next = Active { item_id: Some(item.id), card };
        match found.iter_mut().find(|a| a.card.tag == next.card.tag) {
            Some(same) => *same = next,
            None => found.push(next),
        }
    }
    Ok(found)
}

pub fn active_cards(tx: &Tx<'_>, story: &str) -> s::Result<Vec<StoryCard>> {
    Ok(active(tx, story)?.into_iter().map(|a| a.card).collect())
}
