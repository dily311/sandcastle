use regex::Regex;
use story::Person;

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedTag {
    pub kind: String,
    pub channel: String,
    pub actor: Option<String>,
    pub body: String,
}

pub fn scan(body: &str, phone: bool, memory: bool, people: &[Person]) -> (String, Vec<ExtractedTag>) {
    let tag = Regex::new(
        r#"(?s)<sms from="([^"]+)">(.*?)</sms>|\[\[scene:(.*?)\]\]|<open id="([^"]+)">(.*?)</open>|<close id="([^"]+)"\s*/>|<chapter title="([^"]+)">|<note\s+kind="(intent|goal|rule|turn)"\s+key="([^"]+)"(?:\s+status="(active|done)")?>(.*?)</note>"#,
    )
    .unwrap();
    let mut clean = String::new();
    let mut out = Vec::new();
    let mut cursor = 0;
    let mut fence = false;
    let mut inline = false;
    let mut index = 0;
    while index < body.len() {
        if body[index..].starts_with("```") {
            fence = !fence;
            index += 3;
            continue;
        }
        if !fence && body[index..].starts_with('`') {
            inline = !inline;
            index += 1;
            continue;
        }
        if fence || inline {
            index += body[index..].chars().next().unwrap().len_utf8();
            continue;
        }
        if let Some(found) = tag.find_at(body, index) {
            clean.push_str(&body[cursor..found.start()]);
            let captures = tag.captures(&body[found.start()..found.end()]).unwrap();
            let event = if let Some(name) = captures.get(1) {
                let person = people.iter().find(|p| p.name == name.as_str());
                match (phone, person) {
                    (true, Some(person)) => Some(ExtractedTag {
                        kind: "message".into(),
                        channel: format!("dm:{}", person.id),
                        actor: Some(person.id.clone()),
                        body: captures[2].to_owned(),
                    }),
                    _ => None,
                }
            } else if let Some(scene) = captures.get(3) {
                phone.then(|| ExtractedTag {
                    kind: "scene".into(),
                    channel: "scene".into(),
                    actor: None,
                    body: scene.as_str().into(),
                })
            } else if let Some(id) = captures.get(4) {
                memory.then(|| ExtractedTag {
                    kind: "open".into(),
                    channel: "scene".into(),
                    actor: None,
                    body: format!("{}\n{}", id.as_str(), captures.get(5).unwrap().as_str()),
                })
            } else if let Some(id) = captures.get(6) {
                memory.then(|| ExtractedTag {
                    kind: "close".into(),
                    channel: "scene".into(),
                    actor: None,
                    body: id.as_str().into(),
                })
            } else if let Some(title) = captures.get(7) {
                memory.then(|| ExtractedTag {
                    kind: "chapter".into(),
                    channel: "scene".into(),
                    actor: None,
                    body: title.as_str().into(),
                })
            } else if let (Some(n_kind), Some(n_key), Some(n_body)) = (captures.get(8), captures.get(9), captures.get(11)) {
                let n_status = captures.get(10).map_or("active", |m| m.as_str());
                memory.then(|| ExtractedTag {
                    kind: "note".into(),
                    channel: "scene".into(),
                    actor: None,
                    body: serde_json::json!({
                        "kind": n_kind.as_str(),
                        "key": n_key.as_str(),
                        "status": n_status,
                        "body": n_body.as_str().trim(),
                    })
                    .to_string(),
                })
            } else {
                None
            };
            if let Some(event) = event {
                out.push(event);
            } else {
                clean.push_str(found.as_str());
            }
            cursor = found.end();
            index = found.end();
        } else {
            index += body[index..].chars().next().unwrap().len_utf8();
        }
    }
    clean.push_str(&body[cursor..]);
    (clean, out)
}

pub fn strip_for_stream(partial: &str) -> String {
    let starts = ["<sms", "[[scene:", "<open", "<close", "<chapter", "<note"];
    let mut index = 0;
    let mut fence = false;
    let mut inline = false;
    let mut pending: Option<(usize, &'static str)> = None;
    while index < partial.len() {
        if partial[index..].starts_with("```") {
            fence = !fence;
            index += 3;
            continue;
        }
        if !fence && partial[index..].starts_with('`') {
            inline = !inline;
            index += 1;
            continue;
        }
        if fence || inline {
            index += partial[index..].chars().next().unwrap().len_utf8();
            continue;
        }
        if let Some((_, closing)) = pending {
            if partial[index..].starts_with(closing) {
                pending = None;
                index += closing.len();
                continue;
            }
        }
        if let Some(prefix) = starts.iter().find(|prefix| partial[index..].starts_with(**prefix)) {
            let closing = match *prefix {
                "[[scene:" => "]]",
                "<sms" => "</sms>",
                "<open" => "</open>",
                "<close" => "/>",
                _ => ">",
            };
            pending = Some((index, closing));
            index += prefix.len();
            continue;
        }
        index += partial[index..].chars().next().unwrap().len_utf8();
    }
    pending.map_or_else(|| partial.to_owned(), |(start, _)| partial[..start].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn scanner_skips_code_and_leaves_disabled_or_unresolved_tags() {
        let person = Person {
            id: "y".into(),
            kind: "character".into(),
            name: "Yuna".into(),
            card: json!({}),
            meta: json!({}),
        };
        let (clean, tags) = scan(
            "`<sms from=\"Yuna\">x</sms>` <sms from=\"Missing\">z</sms> <sms from=\"Yuna\">hi</sms>",
            true,
            false,
            &[person],
        );
        assert!(clean.contains("`<sms"));
        assert!(clean.contains("Missing"));
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].channel, "dm:y");
    }
    #[test]
    fn stream_hides_incomplete_tags_and_scans_blocks() {
        assert_eq!(strip_for_stream("hello <sms from=\"Y"), "hello ");
        assert_eq!(strip_for_stream("`<sms from=\"Y"), "`<sms from=\"Y");
        let (clean, tags) = scan("```\n<open id=\"x\">keep</open>\n``` <open id=\"x\">body</open>", false, true, &[]);
        assert!(clean.contains("<open"));
        assert_eq!(tags.len(), 1);
    }

    #[test]
    fn every_enabled_tag_maps_to_its_event_kind() {
        let input = "A [[scene:rain]] <open id=\"promise\">call tomorrow</open> <close id=\"promise\"/> <chapter title=\"Night\">";
        let (clean, tags) = scan(input, true, true, &[]);
        assert_eq!(clean, "A    ");
        assert_eq!(
            tags.iter().map(|tag| tag.kind.as_str()).collect::<Vec<_>>(),
            ["scene", "open", "close", "chapter"]
        );
    }

    #[test]
    fn scene_transition_stays_in_the_body_without_the_phone_plugin() {
        let (clean, tags) = scan("A [[scene:rain]] B", false, true, &[]);
        assert_eq!(clean, "A [[scene:rain]] B");
        assert!(tags.is_empty());
    }
}
