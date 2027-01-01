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
    pub fn aliases(&self) -> &HashMap<String, String> {
        &self.names
    }

    pub fn policy_digest(&self, story_cards_enabled: bool) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update([u8::from(story_cards_enabled)]);
        h.update((self.character.len() as u64).to_le_bytes());
        h.update(self.character.as_bytes());
        h.update((self.user.len() as u64).to_le_bytes());
        h.update(self.user.as_bytes());
        let mut names: Vec<(&String, &String)> = self.names.iter().collect();
        names.sort_unstable();
        h.update((names.len() as u64).to_le_bytes());
        for (k, v) in names {
            h.update((k.len() as u64).to_le_bytes());
            h.update(k.as_bytes());
            h.update((v.len() as u64).to_le_bytes());
            h.update(v.as_bytes());
        }
        let cards_json = serde_json::to_string(&self.cards).unwrap_or_default();
        h.update((cards_json.len() as u64).to_le_bytes());
        h.update(cards_json.as_bytes());
        let rules_json = serde_json::to_string(&self.rules).unwrap_or_default();
        h.update((rules_json.len() as u64).to_le_bytes());
        h.update(rules_json.as_bytes());
        format!("{:x}", h.finalize())
    }

    pub fn draw_checked(&self, text: &str, from_model: bool, depth: u32, streaming: bool) -> (Vec<t::CardNode>, u32) {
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
        let nodes = if from_model {
            t::split_speech(nodes, &|name| self.names.get(&name.to_lowercase()).cloned())
        } else {
            nodes
        };
        (nodes, shown.skipped_rules)
    }

    pub fn draw(&self, text: &str, from_model: bool, depth: u32, streaming: bool) -> Vec<t::CardNode> {
        self.draw_checked(text, from_model, depth, streaming).0
    }

    fn render_visible_at(&self, text: &str, from_model: bool, depth: u32, story_cards_enabled: bool) -> Option<String> {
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
        let shown = t::RegexProcessor(&self.rules).apply(&t::strip_variables_with(text, false), place, t::RegexTarget::Display, &context, false);
        if shown.skipped_rules > 0 {
            return None;
        }
        if !story_cards_enabled {
            return Some(shown.text);
        }
        let mut nodes = t::render_cards(&shown.text, &self.cards, false);
        self.name_pictures(&mut nodes);
        let nodes = if from_model {
            t::split_speech(nodes, &|name| self.names.get(&name.to_lowercase()).cloned())
        } else {
            nodes
        };
        let mut out = String::new();
        flatten_card_nodes(&nodes, &mut out);
        Some(out)
    }

    /// Dual-checked display pipeline: verifies depth invariance on raw input, compares against
    /// hidden-span-stripped input, and sanitizes both through `sanitize_epub_text`.
    pub(crate) fn verified_visible_text(
        &self,
        raw: &str,
        from_model: bool,
        story_cards_enabled: bool,
        reasoning: &crate::app_settings::ReasoningSettingsV1,
    ) -> Option<String> {
        use crate::epub::sanitize::{sanitize_epub_text, SanitizeOutcome};
        let place = if from_model {
            t::RegexPlacement::AiOutput
        } else {
            t::RegexPlacement::UserInput
        };
        let mut checkpoints = vec![0u32];
        for rule in &self.rules {
            if rule.disabled || !rule.markdown_only || !rule.placement.contains(&place) {
                continue;
            }
            if let Some(min_d) = rule.min_depth {
                checkpoints.push(min_d);
            }
            if let Some(max_d) = rule.max_depth {
                checkpoints.push(max_d);
                checkpoints.push(max_d.saturating_add(1));
                checkpoints.push(u32::MAX);
            }
        }
        checkpoints.sort_unstable();
        checkpoints.dedup();

        let mut raw_rendered: Option<String> = None;
        for depth in checkpoints {
            let rendered = self.render_visible_at(raw, from_model, depth, story_cards_enabled)?;
            match &raw_rendered {
                None => raw_rendered = Some(rendered),
                Some(prev) if prev != &rendered => return None,
                Some(_) => {}
            }
        }
        let raw_rendered = raw_rendered?;
        let stripped = without_hidden(raw, reasoning)?;
        let stripped_rendered = self.render_visible_at(&stripped, from_model, 0, story_cards_enabled)?;
        let SanitizeOutcome::Ok(clean_raw) = sanitize_epub_text(&raw_rendered, reasoning) else {
            return None;
        };
        let SanitizeOutcome::Ok(clean_stripped) = sanitize_epub_text(&stripped_rendered, reasoning) else {
            return None;
        };
        if clean_raw.is_empty() || clean_raw != clean_stripped {
            return None;
        }
        Some(clean_raw)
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

fn push_segment(out: &mut String, part: &str) {
    let trimmed = part.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(trimmed);
}

fn flatten_card_nodes(nodes: &[t::CardNode], out: &mut String) {
    use t::CardNodeKind as K;
    for node in nodes {
        match node.kind {
            K::Divider => {}
            K::Image => {
                if let Some(c) = node.props.get("caption").or_else(|| node.props.get("alt")) {
                    push_segment(out, c);
                }
            }
            K::Gauge | K::Stat => {
                let mut parts = Vec::new();
                for key in ["label", "value", "note"] {
                    if let Some(v) = node.props.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                        parts.push(v);
                    }
                }
                if !parts.is_empty() {
                    push_segment(out, &parts.join(" "));
                }
                push_segment(out, &node.text);
                flatten_card_nodes(&node.children, out);
            }
            K::Box | K::Table | K::Fold => {
                if let Some(title) = node.props.get("title") {
                    push_segment(out, title);
                }
                push_segment(out, &node.text);
                flatten_card_nodes(&node.children, out);
            }
            K::Speech => {
                let text = node.text.trim();
                if let Some(name) = node.props.get("name").map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    if !text.is_empty() {
                        push_segment(out, &format!("{name}: {text}"));
                    }
                } else {
                    push_segment(out, text);
                }
                flatten_card_nodes(&node.children, out);
            }
            K::Markdown | K::Stack | K::Row | K::Grid | K::Text | K::Badge | K::Button | K::Choice => {
                push_segment(out, &node.text);
                flatten_card_nodes(&node.children, out);
            }
        }
    }
}
/// Global rules precede the selected preset, followed by character and story rules.
/// Older imports may still have an identical, independently editable global copy.
pub(crate) fn insert_preset_rules(rules: &mut Vec<t::RegexScript>, global_end: usize, preset: &t::Preset) {
    if preset.regex_enabled != Some(true) || preset.regex_scripts.is_empty() {
        return;
    }
    let extra: Vec<_> = preset
        .regex_scripts
        .iter()
        .filter(|rule| !rules[..global_end].contains(rule))
        .cloned()
        .collect();
    rules.splice(global_end..global_end, extra);
}

pub fn look(tx: &Tx<'_>, story: &str) -> s::Result<Look> {
    let record = s::story(tx, story)?;
    let mut rules = vec![];
    let mut global_end = 0;
    for item in s::library_in_scope(tx, story, "regex")? {
        rules.extend(t::parse_regex_scripts(item.data_json.as_bytes()).unwrap_or_default());
        if item.scope == "global" {
            global_end = rules.len();
        }
    }
    if let Some(preset) = s::story_preset(tx, story)?.and_then(|raw| t::parse_preset(raw.as_bytes()).ok()) {
        insert_preset_rules(&mut rules, global_end, &preset);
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
