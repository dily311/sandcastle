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

/// Everything that changes how the entries of a story look.
pub struct Look {
    cards: Vec<StoryCard>,
    rules: Vec<t::RegexScript>,
    character: String,
    user: String,
}
impl Look {
    pub fn draw(&self, text: &str, from_model: bool, depth: u32, streaming: bool) -> Vec<t::CardNode> {
        let context = t::RegexContext {
            character: &self.character,
            user: &self.user,
            depth,
        };
        let place = if from_model {
            t::RegexPlacement::AiOutput
        } else {
            t::RegexPlacement::UserInput
        };
        let shown = t::RegexProcessor(&self.rules).apply(&t::strip_variables(text), place, t::RegexTarget::Display, &context, false);
        t::render_cards(&shown.text, &self.cards, streaming)
    }
}
pub fn look(tx: &Tx<'_>, story: &str) -> s::Result<Look> {
    let record = s::story(tx, story)?;
    let mut rules = vec![];
    for item in s::library_in_scope(tx, story, "regex")? {
        rules.extend(t::parse_regex_scripts(item.data_json.as_bytes()).unwrap_or_default());
    }
    let user = match &record.persona_id {
        Some(id) => s::person_name(tx, id)?,
        None => "User".into(),
    };
    let cast = s::list_cast(tx, story)?;
    Ok(Look {
        cards: active_cards(tx, story)?,
        rules,
        character: cast.into_iter().find(|c| c.kind != "persona").map_or(record.title, |c| c.name),
        user,
    })
}

pub fn active_cards(tx: &Tx<'_>, story: &str) -> s::Result<Vec<StoryCard>> {
    Ok(active(tx, story)?.into_iter().map(|a| a.card).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shown(rules: serde_json::Value, text: &str, from_model: bool, depth: u32) -> String {
        let look = Look {
            cards: t::default_cards(),
            rules: t::parse_regex_scripts(rules.to_string().as_bytes()).unwrap(),
            character: "유나".into(),
            user: "나".into(),
        };
        look.draw(text, from_model, depth, false).into_iter().map(|n| n.text).collect()
    }

    #[test]
    fn only_display_rules_change_what_is_shown() {
        let rule = |more: serde_json::Value| {
            let mut rule = json!({"scriptName":"r","findRegex":"/비밀/g","replaceString":"{{char}}만 아는 일","placement":[2]});
            rule.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!([rule])
        };
        let text = "비밀이다 <updateVar>{\"set\":{\"a\":1}}</updateVar>";
        assert_eq!(shown(rule(json!({"markdownOnly":true})), text, true, 0).trim(), "유나만 아는 일이다");
        assert_eq!(shown(rule(json!({"markdownOnly":true})), text, false, 0).trim(), "비밀이다");
        assert_eq!(shown(rule(json!({"markdownOnly":true,"maxDepth":2})), text, true, 3).trim(), "비밀이다");
        assert_eq!(shown(rule(json!({})), text, true, 0).trim(), "비밀이다");
        assert_eq!(shown(rule(json!({"promptOnly":true})), text, true, 0).trim(), "비밀이다");
    }
}
