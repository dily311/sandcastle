//! Lines that name who speaks: `[Name|mood]: words`. One reply can hold the words of several people.

use crate::{CardNode, CardNodeKind};

/// The name, the mood, and the words of a line in this form.
pub fn speech_line(line: &str) -> Option<(&str, &str, &str)> {
    let (inside, words) = line.trim_start().strip_prefix('[')?.split_once(']')?;
    let words = words.trim_start().strip_prefix([':', '：'])?.trim();
    let (name, mood) = inside.split_once('|').unwrap_or((inside, ""));
    let name = name.trim();
    (!name.is_empty()).then_some((name, mood.trim(), words))
}
/// The same line as words for people.
pub(crate) fn plain_lines(text: &str) -> String {
    if !text.contains("|") {
        return text.into();
    }
    let lines = text.split('\n').map(|line| match speech_line(line) {
        Some((name, mood, words)) if !mood.is_empty() => format!("{name}: {words}"),
        _ => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}
/// Gives each spoken line a part of its own. A name nobody has leaves the line as it is.
pub fn split_speech(nodes: Vec<CardNode>, who: &dyn Fn(&str) -> Option<String>) -> Vec<CardNode> {
    let mut out = vec![];
    for node in nodes {
        if node.kind != CardNodeKind::Markdown {
            out.push(node);
            continue;
        }
        let mut prose = String::new();
        let mut parts = vec![];
        for line in node.text.split_inclusive('\n') {
            let Some((name, mood, words)) = speech_line(line) else {
                prose.push_str(line);
                continue;
            };
            let Some(id) = who(name) else {
                prose.push_str(line);
                continue;
            };
            flush(&mut prose, &mut parts);
            let props = [
                ("name", name.to_owned()),
                ("mood", mood.to_owned()),
                ("personId", id),
            ];
            parts.push(CardNode {
                kind: CardNodeKind::Speech,
                text: String::new(),
                props: props.map(|(k, v)| (k.to_owned(), v)).into(),
                children: vec![markdown(words.to_owned())],
            });
        }
        if parts.is_empty() {
            out.push(node);
        } else {
            flush(&mut prose, &mut parts);
            out.append(&mut parts);
        }
    }
    out
}
fn markdown(text: String) -> CardNode {
    CardNode {
        kind: CardNodeKind::Markdown,
        text,
        props: Default::default(),
        children: vec![],
    }
}
fn flush(prose: &mut String, parts: &mut Vec<CardNode>) {
    let text = std::mem::take(prose);
    if !text.trim().is_empty() {
        parts.push(markdown(text.trim_matches('\n').to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spoken_lines_become_parts_with_a_speaker_and_a_mood() {
        let who = |name: &str| {
            ["유나", "민지"]
                .contains(&name)
                .then(|| format!("id-{name}"))
        };
        let text =
            "비가 왔다.\n\n[유나|기쁨]: 왔구나!\n[민지]： 늦었어.\n[간판|낡음]: 영업 중\n끝.";
        let parts = split_speech(vec![markdown(text.into())], &who);
        let shown: Vec<_> = parts
            .iter()
            .map(|n| match n.kind {
                CardNodeKind::Speech => format!(
                    "{}/{}={}",
                    n.props["personId"], n.props["mood"], n.children[0].text
                ),
                _ => n.text.clone(),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "비가 왔다.",
                "id-유나/기쁨=왔구나!",
                "id-민지/=늦었어.",
                "[간판|낡음]: 영업 중\n끝."
            ]
        );
        assert_eq!(
            split_speech(vec![markdown("그냥 글\n".into())], &who)[0].text,
            "그냥 글\n"
        );
        assert_eq!(
            crate::spoken_text("[유나|기쁨]: 왔구나!\n[1]: 주석"),
            "유나: 왔구나!\n[1]: 주석"
        );
    }
}
