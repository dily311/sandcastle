//! Story cards in effect for a story: the built-in ones and those in the library.

use std::collections::HashMap;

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
    /// Lowercase names and aliases, and who they are.
    names: HashMap<String, String>,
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
        let shown = t::RegexProcessor(&self.rules).apply(&t::strip_variables_with(text, streaming), place, t::RegexTarget::Display, &context, false);
        let mut nodes = t::render_cards(&shown.text, &self.cards, streaming);
        self.name_pictures(&mut nodes);
        if from_model {
            t::split_speech(nodes, &|name| self.names.get(&name.to_lowercase()).cloned())
        } else {
            nodes
        }
    }
    /// Says whose picture is meant, for those who are in the story.
    fn name_pictures(&self, nodes: &mut [t::CardNode]) {
        for node in nodes {
            let person = node.props.get("person").filter(|_| node.kind == t::CardNodeKind::Image);
            if let Some(id) = person.and_then(|name| self.names.get(&name.trim().to_lowercase())) {
                node.props.insert("personId".into(), id.clone());
            }
            self.name_pictures(&mut node.children);
        }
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
    let host = s::story_host(tx, story)?;
    let cast = s::list_cast(tx, story)?;
    let mut names = HashMap::new();
    for member in cast.iter().filter(|c| c.kind != "persona") {
        let tie = s::tie_of(&s::person(tx, &member.person_id)?).unwrap_or_default();
        for name in tie.aliases.into_iter().chain([member.name.clone()]) {
            names.insert(name.trim().to_lowercase(), member.person_id.clone());
        }
    }
    Ok(Look {
        cards: active_cards(tx, story)?,
        rules,
        character: host
            .map(|h| h.name)
            .or_else(|| cast.into_iter().find(|c| c.kind != "persona").map(|c| c.name))
            .unwrap_or(record.title),
        user,
        names,
    })
}

/// Those the person made. The built-in ones are still drawn where a story already has them.
pub fn own_cards(tx: &Tx<'_>, story: &str) -> s::Result<Vec<StoryCard>> {
    Ok(active(tx, story)?.into_iter().filter(|a| a.item_id.is_some()).map(|a| a.card).collect())
}
pub fn active_cards(tx: &Tx<'_>, story: &str) -> s::Result<Vec<StoryCard>> {
    Ok(active(tx, story)?.into_iter().map(|a| a.card).collect())
}

/// Independently scan every delimiter on the original bytes. In particular a recall
/// span cannot advance the note scanner past the opening of a crossing note.
fn mark_hidden(text: &str, pairs: &[(&str, &str)], mask: &mut [bool]) {
    for range in tavern::native_hidden_ranges(text) {
        mask[range].fill(true);
    }
    let lower = text.to_ascii_lowercase();
    for tag in ["note", "recall", "updatevar", "bgm", "script", "style", "sms", "letter", "think"] {
        let open = format!("<{tag}");
        let close = format!("</{tag}");
        let mut cursor = 0;
        while let Some(pos) = lower[cursor..].find(&open) {
            let start = cursor + pos;
            cursor = start + open.len();
            if lower
                .as_bytes()
                .get(cursor)
                .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'>' | b'/'))
            {
                continue;
            }
            let Some(end) = lower[cursor..].find('>') else {
                mask[start..].fill(true);
                break;
            };
            let single = lower[cursor..cursor + end].trim_end().ends_with('/');
            cursor += end + 1;
            if !single {
                let end = lower[cursor..]
                    .match_indices(&close)
                    .map(|(p, _)| cursor + p + close.len())
                    .find(|&p| lower.as_bytes().get(p).is_some_and(|b| *b == b'>' || b.is_ascii_whitespace()));
                cursor = end.and_then(|p| lower[p..].find('>').map(|n| p + n + 1)).unwrap_or(text.len());
            }
            mask[start..cursor].fill(true);
        }
    }
    for (open, close) in std::iter::once(("{{", "}}")).chain(pairs.iter().copied()) {
        let mut at = 0;
        while let Some(pos) = text[at..].find(open) {
            let start = at + pos;
            at = start + open.len();
            at = text[at..].find(close).map_or(text.len(), |p| at + p + close.len());
            mask[start..at].fill(true);
        }
    }
}

/// None means the work budget was exhausted. An empty visible string is still Some.
pub(crate) fn without_hidden(body: &str, settings: &crate::app_settings::ReasoningSettingsV1) -> Option<String> {
    use tavern::surface_tags::{private_dispatch_ranges, private_scene_ranges};
    let mut pairs = settings
        .formats
        .values()
        .filter(|p| !p.open.is_empty() && !p.close.is_empty())
        .map(|p| (p.open.as_str(), p.close.as_str()))
        .collect::<Vec<_>>();
    pairs.sort_unstable();
    pairs.dedup();
    if pairs.len() > 32 || body.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut budget = 32usize * 1024 * 1024;
    let mut cur = body.to_owned();
    for _ in 0..8 {
        budget = budget.checked_sub(cur.len())?;
        // Charge all independent passes before doing any expensive mapping.
        let scans = 11 + pairs.len();
        budget = budget.checked_sub(cur.len() * (scans + 1 + pairs.len()))?;
        let mut mask = vec![false; cur.len()];
        let dispatch = private_dispatch_ranges(&cur);
        for r in dispatch {
            mask[r].fill(true);
        }
        mark_hidden(&cur, &pairs, &mut mask);
        let mut seen = HashMap::new();
        for (open, close) in std::iter::once(("", "")).chain(pairs.iter().copied()) {
            if !cur.contains('<') && open.is_empty() {
                continue;
            }
            let (removed, text, map) = private_scene_ranges(&cur, open, close);
            for r in removed {
                mask[r].fill(true);
            }
            if text == cur {
                continue;
            }
            // Identical text may have different source offsets.
            let hash = crate::media::sha(&[&text]);
            if let std::collections::hash_map::Entry::Vacant(entry) = seen.entry(hash.clone()) {
                budget = budget.checked_sub(text.len() * scans)?;
                let mut hidden = vec![false; text.len()];
                mark_hidden(&text, &pairs, &mut hidden);
                entry.insert(hidden);
            }
            for (&removed, index) in seen[&hash].iter().zip(map) {
                mask[index] |= removed;
            }
        }
        if !mask.contains(&true) {
            return Some(cur);
        }
        let mut i = 0;
        cur.retain(|c| {
            let keep = !mask[i];
            i += c.len_utf8();
            keep
        });
    }
    None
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
            names: HashMap::new(),
        };
        look.draw(text, from_model, depth, false).into_iter().map(|n| n.text).collect()
    }

    #[test]
    fn a_picture_belongs_to_someone_in_the_story() {
        let look = Look {
            cards: vec![],
            rules: vec![],
            character: "유나".into(),
            user: "나".into(),
            names: HashMap::from([("유나".into(), "y".into())]),
        };
        let nodes = look.draw(
            "<Box><Image person=\"유나\" personId=\"z\" label=\"웃음\"/><Image person=\"낯선이\" label=\"웃음\"/></Box>",
            true,
            0,
            false,
        );
        let ids: Vec<_> = nodes[0].children.iter().map(|n| n.props.get("personId").map(String::as_str)).collect();
        assert_eq!(ids, [Some("y"), None]);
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
