//! Story cards: things from the story that a message shows as more than text.
//!
//! A message holds short tags such as `<Item name="Old key" rarity="rare">...</Item>`. Each tag is
//! a template made of a few primitives (`<Box>`, `<Text>`, ...), which a message may also use
//! directly. Names start with a capital, so HTML from SillyTavern cards is never touched, and
//! nothing here can carry a script, a style, or a link.

use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const MAX_NAME_CHARS: usize = 40;
const MAX_TAG_BYTES: usize = 4000;
const MAX_CARD_TEMPLATE_BYTES: usize = 16 * 1024;
const MAX_ATTRIBUTES: usize = 20;
const MAX_DEPTH: usize = 12;
const MAX_NODES: usize = 500;
const MAX_OPEN: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardNodeKind {
    /// Markdown between or inside the parts.
    Markdown,
    Box,
    Stack,
    Row,
    /// Parts in columns.
    Grid,
    Text,
    Image,
    Badge,
    Gauge,
    /// One value and its name.
    Stat,
    /// Holds rows written with `|`.
    Table,
    /// Opens when pressed.
    Fold,
    Divider,
    /// Sends `text` as the reply when pressed, and stays.
    Button,
    /// Sends `text` as the reply when pressed. The others go.
    Choice,
    /// What one person says. The model never writes it as a tag.
    Speech,
}
impl CardNodeKind {
    fn primitive(name: &str) -> Option<(Self, &'static [&'static str])> {
        Some(match name {
            "Box" => (Self::Box, &["tone", "title"]),
            "Stack" => (Self::Stack, &["direction", "align", "gap"]),
            "Row" => (Self::Row, &["align"]),
            "Grid" => (Self::Grid, &["columns"]),
            "Text" => (Self::Text, &["bold", "italic", "muted", "size", "align"]),
            "Image" => (Self::Image, &["person", "label", "alt", "caption"]),
            "Badge" => (Self::Badge, &["tone"]),
            "Gauge" | "Bar" => (Self::Gauge, &["label", "value", "max", "tone"]),
            "Stat" => (Self::Stat, &["label", "value", "note", "tone"]),
            "Table" => (Self::Table, &["title"]),
            "Fold" => (Self::Fold, &["title", "open"]),
            "Button" => (Self::Button, &["value", "tone"]),
            "Divider" => (Self::Divider, &[]),
            "Choice" => (Self::Choice, &["value"]),
            _ => return None,
        })
    }
}
/// Parts whose names no story card may take. A card may be called like one of the others, and then
/// the card is meant.
fn reserved(name: &str) -> bool {
    matches!(
        name,
        "Box" | "Row" | "Text" | "Image" | "Badge" | "Bar" | "Divider" | "Choice"
    )
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardNode {
    pub kind: CardNodeKind,
    pub text: String,
    pub props: BTreeMap<String, String>,
    pub children: Vec<CardNode>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct CardAttribute {
    pub name: String,
    pub description: String,
    pub default: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StoryCard {
    /// `Item` for `<Item>`.
    pub tag: String,
    /// Tells the model when to use it.
    pub description: String,
    pub attributes: Vec<CardAttribute>,
    /// Primitives with `{{attribute}}` and at most one `{{children}}`.
    pub template: String,
}
impl StoryCard {
    /// How the model sees it.
    pub fn prompt_line(&self) -> String {
        let attributes: String = self
            .attributes
            .iter()
            .map(|a| format!(" {}=\"…\"", a.name))
            .collect();
        let tag = &self.tag;
        let usage = if self.template.contains("{{children}}") {
            format!("<{tag}{attributes}>text</{tag}>")
        } else {
            format!("<{tag}{attributes} />")
        };
        let notes = self
            .attributes
            .iter()
            .filter(|a| !a.description.trim().is_empty())
            .map(|a| format!("{}: {}", a.name, a.description.trim()));
        let about = Some(self.description.trim().to_owned()).filter(|d| !d.is_empty());
        let about: Vec<_> = about.into_iter().chain(notes).collect();
        if about.is_empty() {
            usage
        } else {
            format!("{usage} — {}", about.join("; "))
        }
    }
}

pub fn default_cards() -> Vec<StoryCard> {
    let attribute = |name: &str, description: &str, default: &str| CardAttribute {
        name: name.into(),
        description: description.into(),
        default: default.into(),
    };
    vec![
        StoryCard {
            tag: "Item".into(),
            description: "an object found, given, or examined, with what is seen on it".into(),
            attributes: vec![
                attribute("name", "", ""),
                attribute("rarity", "common, uncommon, rare, epic, or legendary", "common"),
            ],
            template: "<Box tone=\"{{rarity}}\"><Row><Text bold>{{name}}</Text><Badge tone=\"{{rarity}}\">{{rarity}}</Badge></Row>{{children}}</Box>".into(),
        },
        StoryCard {
            tag: "Letter".into(),
            description: "a letter, note, or other handwriting, word for word".into(),
            attributes: vec![attribute("to", "", ""), attribute("from", "", "")],
            template: "<Box tone=\"paper\"><Text muted>{{to}}</Text>{{children}}<Text align=\"end\">{{from}}</Text></Box>".into(),
        },
    ]
}

fn valid_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name.len() <= MAX_NAME_CHARS
        && name.chars().all(name_char)
}
fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}
fn attribute_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

pub fn parse_story_card(bytes: &[u8]) -> Result<StoryCard> {
    let card: StoryCard = serde_json::from_slice(bytes)?;
    let mut names = HashSet::from(["children"]);
    let attributes = card.attributes.len() <= MAX_ATTRIBUTES
        && card.attributes.iter().all(|a| {
            !a.name.is_empty()
                && a.name.len() <= MAX_NAME_CHARS
                && a.name.chars().all(attribute_char)
                && names.insert(&a.name)
        });
    let slots = card.template.split("{{").skip(1).all(|part| {
        part.split_once("}}")
            .is_some_and(|(name, _)| names.contains(name))
    });
    let valid = attributes
        && slots
        && valid_name(&card.tag)
        && !reserved(&card.tag)
        && !card.template.trim().is_empty()
        && card.template.len() <= MAX_CARD_TEMPLATE_BYTES
        && card.template.matches("{{children}}").count() <= 1
        && balanced(&card.template)
        && only_primitives(&parse(&card.template, false), 0);
    valid.then_some(card).ok_or(TavernError::Invalid)
}
/// Messages may forget to close a tag. A template may not.
fn balanced(template: &str) -> bool {
    let tokens = tokens(template, false);
    let count = |wanted: fn(&Token<'_>) -> bool| tokens.iter().filter(|t| wanted(t)).count();
    count(|t| matches!(t, Token::Open { holds: true, .. }))
        == count(|t| matches!(t, Token::Close { .. }))
}
fn only_primitives(nodes: &[Raw<'_>], depth: usize) -> bool {
    nodes.iter().all(|node| match node {
        Raw::Text(_) => true,
        Raw::Loose(_) => false,
        Raw::Tag { name, children, .. } => {
            depth < MAX_DEPTH
                && CardNodeKind::primitive(name).is_some()
                && only_primitives(children, depth + 1)
        }
    })
}

type Attributes = Vec<(String, String)>;
enum Token<'a> {
    Text(&'a str),
    Open {
        raw: &'a str,
        name: &'a str,
        attributes: Attributes,
        /// Whether anything can be inside it.
        holds: bool,
    },
    Close {
        raw: &'a str,
        name: &'a str,
    },
}
enum Raw<'a> {
    Text(&'a str),
    /// A tag without its other half. Text, unless its name is known.
    Loose(&'a str),
    Tag {
        name: &'a str,
        attributes: Attributes,
        children: Vec<Raw<'a>>,
    },
}
enum Scan<'a> {
    Tag(Token<'a>, usize),
    /// The text ends inside what may be a tag.
    Partial,
    No,
}

fn unescape(value: &str) -> String {
    if !value.contains('&') {
        return value.to_owned();
    }
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Reads one tag at the start of `text`, which begins with `<`.
fn scan(text: &str) -> Scan<'_> {
    let mut end = text.len().min(MAX_TAG_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = if end == text.len() {
        Scan::Partial
    } else {
        Scan::No
    };
    let body = &text[1..end];
    let (closing, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
    let name_len = body.find(|c| !name_char(c)).unwrap_or(body.len());
    let name = &body[..name_len];
    if !name.is_empty() && !valid_name(name) {
        return Scan::No;
    }
    let mut rest = &body[name_len..];
    if rest.is_empty() {
        return cut;
    }
    if name.is_empty() || !rest.starts_with(|c: char| c.is_whitespace() || matches!(c, '/' | '>')) {
        return Scan::No;
    }
    let mut attributes = vec![];
    loop {
        rest = rest.trim_start();
        let done = |rest: &str| end - rest.len();
        if let Some(after) = rest.strip_prefix('>') {
            let len = done(after);
            let raw = &text[..len];
            let token = if closing {
                Token::Close { raw, name }
            } else {
                Token::Open {
                    raw,
                    name,
                    attributes,
                    holds: true,
                }
            };
            return Scan::Tag(token, len);
        }
        if let Some(after) = rest.strip_prefix("/>") {
            let len = done(after);
            let raw = &text[..len];
            return Scan::Tag(
                Token::Open {
                    raw,
                    name,
                    attributes,
                    holds: false,
                },
                len,
            );
        }
        if rest.is_empty() || rest == "/" {
            return cut;
        }
        let key_len = rest.find(|c| !attribute_char(c)).unwrap_or(rest.len());
        if key_len == 0 || attributes.len() == MAX_ATTRIBUTES {
            return Scan::No;
        }
        let key = rest[..key_len].to_owned();
        rest = rest[key_len..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            attributes.push((key, "true".to_owned()));
            continue;
        };
        let value = value.trim_start();
        let Some(quote) = value.chars().next() else {
            return cut;
        };
        let close = match quote {
            '"' | '\'' => Some(quote),
            '“' | '”' => Some('”'),
            '{' => Some('}'),
            _ => None,
        };
        let (value, after) = match close {
            Some(close) => {
                let inner = &value[quote.len_utf8()..];
                let Some((inner, after)) = inner.split_once(close) else {
                    return cut;
                };
                let inner = if quote == '{' {
                    inner.trim().trim_matches(['"', '\'', '`'])
                } else {
                    inner
                };
                (inner, after)
            }
            None => value.split_at(
                value
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(value.len()),
            ),
        };
        attributes.push((key, unescape(value)));
        rest = after;
    }
}

/// How much of `text`, which begins with a backtick, is code.
fn code_len(text: &str) -> usize {
    if let Some(inner) = text.strip_prefix("```") {
        return inner.find("```").map_or(text.len(), |at| at + 6);
    }
    let line = text.split('\n').next().unwrap_or_default();
    line[1..].find('`').map_or(1, |at| at + 2)
}

fn tokens(text: &str, streaming: bool) -> Vec<Token<'_>> {
    let mut out = vec![];
    let (mut start, mut at) = (0, 0);
    while let Some(found) = text[at..].find(['<', '`']) {
        at += found;
        if text[at..].starts_with('`') {
            at += code_len(&text[at..]);
            continue;
        }
        match scan(&text[at..]) {
            Scan::Tag(token, len) => {
                out.push(Token::Text(&text[start..at]));
                out.push(token);
                at += len;
                start = at;
            }
            Scan::Partial if streaming => {
                out.push(Token::Text(&text[start..at]));
                return out;
            }
            Scan::Partial | Scan::No => at += 1,
        }
    }
    out.push(Token::Text(&text[start..]));
    out
}

type Frame<'a> = (&'a str, Attributes, Vec<Raw<'a>>);
/// Never closes the root.
fn close<'a>(stack: &mut Vec<Frame<'a>>) {
    if stack.len() > 1 {
        if let Some((name, attributes, children)) = stack.pop() {
            if let Some(parent) = stack.last_mut() {
                parent.2.push(Raw::Tag {
                    name,
                    attributes,
                    children,
                });
            }
        }
    }
}

/// While streaming, an open tag holds everything after it. In finished text a tag that was never
/// closed holds nothing, so a forgotten close cannot swallow the rest of the message.
fn parse(text: &str, streaming: bool) -> Vec<Raw<'_>> {
    let tokens = tokens(text, streaming);
    let mut open: Vec<usize> = vec![];
    let mut paired = HashSet::new();
    for (i, token) in tokens.iter().enumerate() {
        match token {
            // The limit keeps the recursion below away from the end of the stack.
            Token::Open { holds: true, .. } if open.len() < MAX_OPEN => open.push(i),
            Token::Close { name, .. } => {
                let partner = open
                    .iter()
                    .rposition(|&o| matches!(&tokens[o], Token::Open { name: n, .. } if n == name));
                if let Some(at) = partner {
                    paired.extend([open[at], i]);
                    open.truncate(at);
                }
            }
            _ => {}
        }
    }
    if streaming {
        paired.extend(open);
    }
    let mut stack: Vec<Frame<'_>> = vec![("", vec![], vec![])];
    for (i, token) in tokens.into_iter().enumerate() {
        let leaf = match token {
            Token::Open {
                name,
                attributes,
                holds: true,
                ..
            } if paired.contains(&i) => {
                stack.push((name, attributes, vec![]));
                continue;
            }
            Token::Close { .. } if paired.contains(&i) => {
                close(&mut stack);
                continue;
            }
            Token::Open {
                name,
                attributes,
                holds,
                ..
            } if !holds || !attributes.is_empty() || CardNodeKind::primitive(name).is_some() => {
                Raw::Tag {
                    name,
                    attributes,
                    children: vec![],
                }
            }
            Token::Open { raw, .. } | Token::Close { raw, .. } => Raw::Loose(raw),
            Token::Text(t) => Raw::Text(t),
        };
        if let Some(top) = stack.last_mut() {
            top.2.push(leaf);
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    stack.pop().map(|root| root.2).unwrap_or_default()
}

struct Renderer<'a> {
    cards: &'a [StoryCard],
    left: usize,
}
/// What a template's `{{...}}` stand for.
struct Fill {
    values: BTreeMap<String, String>,
    children: Vec<CardNode>,
}
fn fill(text: &str, values: &BTreeMap<String, String>) -> String {
    let mut parts = text.split("{{");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if let Some((name, after)) = part.split_once("}}") {
            out.push_str(values.get(name).map_or("", String::as_str));
            out.push_str(after);
        }
    }
    out
}
fn push_markdown(out: &mut Vec<CardNode>, text: &str) {
    match out.last_mut() {
        Some(last) if last.kind == CardNodeKind::Markdown => last.text.push_str(text),
        _ => out.push(CardNode {
            kind: CardNodeKind::Markdown,
            text: text.to_owned(),
            props: BTreeMap::new(),
            children: vec![],
        }),
    }
}
fn tidy(mut nodes: Vec<CardNode>) -> Vec<CardNode> {
    nodes.retain_mut(|n| {
        if n.kind != CardNodeKind::Markdown {
            return true;
        }
        n.text = n.text.trim_matches(['\n', '\r']).to_owned();
        !n.text.trim().is_empty()
    });
    nodes
}
impl Renderer<'_> {
    fn nodes(
        &mut self,
        raw: &[Raw<'_>],
        depth: usize,
        mut slot: Option<&mut Fill>,
    ) -> Vec<CardNode> {
        let mut out = vec![];
        for node in raw {
            let (name, attributes, children) = match node {
                Raw::Loose(t) => {
                    push_markdown(&mut out, t);
                    continue;
                }
                Raw::Text(t) => {
                    match &mut slot {
                        None => push_markdown(&mut out, t),
                        Some(slot) => {
                            let (before, after) = t
                                .split_once("{{children}}")
                                .map_or((*t, None), |(b, a)| (b, Some(a)));
                            push_markdown(&mut out, &fill(before, &slot.values));
                            if let Some(after) = after {
                                out.append(&mut slot.children);
                                push_markdown(&mut out, &fill(after, &slot.values));
                            }
                        }
                    }
                    continue;
                }
                Raw::Tag {
                    name,
                    attributes,
                    children,
                } => (*name, attributes, children),
            };
            if self.left == 0 || depth >= MAX_DEPTH {
                push_markdown(&mut out, &plain_node(node, false));
                continue;
            }
            self.left -= 1;
            // A template is made of parts only.
            let card = if slot.is_none() && !reserved(name) {
                self.cards.iter().rev().find(|c| c.tag == name)
            } else {
                None
            };
            let part = CardNodeKind::primitive(name).filter(|_| card.is_none());
            if let Some((kind, known)) = part {
                let props: BTreeMap<_, _> = attributes
                    .iter()
                    .filter(|(k, _)| known.contains(&k.as_str()))
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            slot.as_ref()
                                .map_or_else(|| v.clone(), |s| fill(v, &s.values)),
                        )
                    })
                    .filter(|(_, v)| !v.trim().is_empty())
                    .collect();
                let children = self.nodes(children, depth + 1, slot.as_deref_mut());
                out.extend(primitive(kind, props, children));
            } else if let Some(card) = card {
                let mut values: BTreeMap<_, _> = card
                    .attributes
                    .iter()
                    .map(|a| (a.name.clone(), a.default.clone()))
                    .collect();
                for (key, value) in attributes {
                    if let Some(slot) = values.get_mut(key).filter(|_| !value.trim().is_empty()) {
                        value.clone_into(slot);
                    }
                }
                let children = self.nodes(children, depth + 1, slot.as_deref_mut());
                let mut filled = Fill { values, children };
                out.extend(self.nodes(&parse(&card.template, false), depth + 1, Some(&mut filled)));
            } else {
                push_markdown(&mut out, &plain_node(node, false));
            }
        }
        tidy(out)
    }
}
/// Parts with nothing to show disappear, so templates need no conditions.
fn primitive(
    kind: CardNodeKind,
    props: BTreeMap<String, String>,
    children: Vec<CardNode>,
) -> Option<CardNode> {
    let mut text = String::new();
    let number = |key| {
        props
            .get(key)
            .and_then(|v: &String| v.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite())
    };
    let shown = match kind {
        CardNodeKind::Divider => true,
        CardNodeKind::Image => props.contains_key("label"),
        CardNodeKind::Stat => props.contains_key("value"),
        CardNodeKind::Gauge => {
            number("value").is_some()
                && (!props.contains_key("max") || number("max").is_some_and(|n| n > 0.0))
        }
        CardNodeKind::Choice | CardNodeKind::Button => {
            text = props.get("value").cloned().unwrap_or_else(|| {
                let label: Vec<_> = children
                    .iter()
                    .map(|c| c.text.trim())
                    .filter(|t| !t.is_empty())
                    .collect();
                label.join(" ")
            });
            !children.is_empty() && !text.is_empty()
        }
        _ => !children.is_empty(),
    };
    shown.then_some(CardNode {
        kind,
        text,
        props,
        children,
    })
}

/// What to draw for a message. `cards` go from general to specific, and the last of a tag wins.
pub fn render_cards(text: &str, cards: &[StoryCard], streaming: bool) -> Vec<CardNode> {
    let mut renderer = Renderer {
        cards,
        left: MAX_NODES,
    };
    renderer.nodes(&parse(text, streaming), 0, None)
}

/// Compare the visible content of two replies without counting empty card markup.
/// Non-text leaves that survive rendering (e.g. an image) occupy one visible slot.
pub fn rendered_content(text: &str, cards: &[StoryCard]) -> String {
    fn collect(nodes: &[CardNode], out: &mut String) {
        for node in nodes {
            if !node.children.is_empty() {
                collect(&node.children, out);
            } else if node.kind == CardNodeKind::Markdown {
                out.push_str(&node.text);
            } else {
                out.push('\u{fffc}');
            }
        }
    }
    let mut out = String::new();
    collect(&render_cards(text, cards, false), &mut out);
    out
}

fn plain_nodes(nodes: &[Raw<'_>], labelled: bool) -> String {
    nodes.iter().map(|n| plain_node(n, labelled)).collect()
}
fn plain_node(node: &Raw<'_>, labelled: bool) -> String {
    let (name, attributes, children) = match node {
        Raw::Text(t) | Raw::Loose(t) => return (*t).to_owned(),
        Raw::Tag {
            name,
            attributes,
            children,
        } => (*name, attributes, children),
    };
    let get = |key: &str| {
        attributes
            .iter()
            .find(|(k, _)| k == key)
            .map_or("", |(_, v)| v.trim())
    };
    // A card that is called like a part has attributes of its own.
    let part = CardNodeKind::primitive(name).filter(|(_, known)| {
        reserved(name) || attributes.iter().all(|(k, _)| known.contains(&k.as_str()))
    });
    let Some((kind, _)) = part else {
        let inside = plain_nodes(children, labelled);
        let values = attributes.iter().filter(|(_, v)| !v.trim().is_empty());
        let head = if labelled {
            let values: Vec<_> = values.map(|(k, v)| format!("{k}: {}", v.trim())).collect();
            if values.is_empty() {
                name.to_owned()
            } else {
                format!("{name} ({})", values.join(", "))
            }
        } else {
            values.map(|(_, v)| v.trim()).collect::<Vec<_>>().join(", ")
        };
        return match (head.is_empty(), inside.trim().is_empty()) {
            (true, _) => inside,
            (_, true) => head,
            _ => format!("{head}: {}", inside.trim()),
        };
    };
    match kind {
        // An offer is not something that happened.
        CardNodeKind::Choice | CardNodeKind::Button | CardNodeKind::Divider => String::new(),
        CardNodeKind::Image => ["alt", "caption", "label"]
            .map(get)
            .into_iter()
            .find(|words| !words.is_empty())
            .unwrap_or_default()
            .to_owned(),
        CardNodeKind::Stat => {
            let words = [get("label"), get("value"), get("note")];
            words.join(" ").trim().to_owned() + "\n"
        }
        CardNodeKind::Table => {
            let inside = plain_nodes(children, labelled);
            let rows = inside.lines().filter(|l| {
                l.chars()
                    .any(|c| !c.is_whitespace() && !matches!(c, '|' | '-' | ':'))
            });
            let cells = |row: &str| {
                let cells: Vec<_> = row.split('|').map(str::trim).collect();
                let cells = cells.into_iter().filter(|c| !c.is_empty());
                cells.collect::<Vec<_>>().join(", ")
            };
            let title = Some(get("title").to_owned()).filter(|t| !t.is_empty());
            let lines: Vec<_> = title.into_iter().chain(rows.map(cells)).collect();
            lines.join("\n") + "\n"
        }
        CardNodeKind::Gauge => {
            let max = Some(get("max"))
                .filter(|m| !m.is_empty())
                .map(|m| format!("/{m}"))
                .unwrap_or_default();
            format!("{} {}{max}", get("label"), get("value"))
                .trim()
                .to_owned()
        }
        CardNodeKind::Row | CardNodeKind::Grid => {
            let parts: Vec<_> = children.iter().map(|c| plain_node(c, labelled)).collect();
            parts
                .iter()
                .map(|p| p.trim())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                + "\n"
        }
        CardNodeKind::Box | CardNodeKind::Fold => {
            let inside = format!("{}\n{}", get("title"), plain_nodes(children, labelled));
            let lines: Vec<_> = inside.lines().filter(|l| !l.trim().is_empty()).collect();
            lines.join("\n")
        }
        _ => plain_nodes(children, labelled),
    }
}
/// Fast path for callers that would otherwise have to load story templates.
pub fn may_contain_cards(text: &str) -> bool {
    text.split('<').skip(1).any(|p| {
        p.trim_start_matches('/')
            .starts_with(|c: char| c.is_ascii_uppercase())
    })
}

fn plain(text: &str, labelled: bool) -> String {
    let text = strip_variables(text);
    if !may_contain_cards(&text) {
        return text;
    }
    plain_nodes(&parse(&text, false), labelled)
        .trim_end()
        .to_owned()
}
/// A message as words for memory, which keep what each thing was: `Item (name: Old key): ...`.
pub fn event_text(body: &str) -> String {
    plain(body, true)
}
/// A message as words for people: speech, translation, and notifications.
pub fn spoken_text(body: &str) -> String {
    crate::speech::plain_lines(&plain(body, false))
}

#[cfg(test)]
mod card_tests {
    use super::*;

    fn show(nodes: &[CardNode]) -> String {
        let show_one = |n: &CardNode| {
            if n.kind == CardNodeKind::Markdown {
                return format!("{:?}", n.text);
            }
            let props: String = n.props.iter().map(|(k, v)| format!(" {k}={v}")).collect();
            let text = if n.text.is_empty() {
                String::new()
            } else {
                format!(" ->{}", n.text)
            };
            format!("{:?}{props}{text}[{}]", n.kind, show(&n.children))
        };
        nodes.iter().map(show_one).collect::<Vec<_>>().join(" ")
    }
    fn render(text: &str) -> String {
        show(&render_cards(text, &default_cards(), false))
    }
    const KEY: &str = "Text bold=true[\"오래된 열쇠\"]";

    #[test]
    fn only_rendered_content_counts_toward_a_reply() {
        let cards = default_cards();
        for empty in [
            "<Text></Text>",
            "<Box><Text>  </Text></Box>",
            "<Bar value='bad'/>",
            "<Image alt='hidden'/>",
        ] {
            assert_eq!(rendered_content(empty, &cards), "");
            assert_eq!(rendered_content(&format!("word{empty}"), &cards), "word");
        }
        assert_eq!(rendered_content("<Text>word</Text>", &cards), "word");
        assert!(rendered_content("<Item name='key'/>", &cards).contains("key"));
        assert!(!rendered_content("<Image label='photo'/>", &cards).is_empty());
    }

    #[test]
    fn a_tag_becomes_its_template() {
        assert_eq!(
            render("그가 손을 폈다.\n<Item name=\"오래된 열쇠\" rarity=\"rare\">등대 문양이 있다.</Item>\n\"받아.\""),
            format!("\"그가 손을 폈다.\" Box tone=rare[Row[{KEY} Badge tone=rare[\"rare\"]] \"등대 문양이 있다.\"] \"\\\"받아.\\\"\"")
        );
        // Missing values fall back to the default, and parts without any disappear.
        assert_eq!(
            render("<Item name='오래된 열쇠' />"),
            format!("Box tone=common[Row[{KEY} Badge tone=common[\"common\"]]]")
        );
        assert_eq!(
            render("<Letter from=\"유나\">보고 싶어.</Letter>"),
            "Box tone=paper[\"보고 싶어.\" Text align=end[\"유나\"]]"
        );
    }

    #[test]
    fn values_are_data_and_never_markup() {
        let out =
            render("<Item name=\"<Choice>x</Choice>{{rarity}}\" onclick=\"x\">{{name}}</Item>");
        assert!(
            out.contains("[\"<Choice>x</Choice>{{rarity}}\"]") && out.contains("\"{{name}}\""),
            "{out}"
        );
        assert!(!out.contains("onclick"));
        assert_eq!(
            render("<Box style=\"x\" tone=\"a\">hi</Box>"),
            "Box tone=a[\"hi\"]"
        );
    }

    #[test]
    fn sloppy_tags_lose_nothing() {
        // Never closed: the text after it stays outside.
        assert_eq!(render("<Text bold>\n다음 문단"), "\"다음 문단\"");
        let open = render("<Item name=\"오래된 열쇠\">\n다음 문단");
        assert!(
            open.starts_with("Box") && open.ends_with("]] \"다음 문단\""),
            "{open}"
        );
        assert_eq!(render("<Box><Text>안녕</Box>"), "Box[\"안녕\"]");
        assert_eq!(
            render("안녕</Box> <Yuna> <START> a < b"),
            "\"안녕</Box> <Yuna> <START> a < b\""
        );
        assert_eq!(
            render("<Potion name=\"물약\">빨갛다</Potion>"),
            "\"물약: 빨갛다\""
        );
        // Attribute spellings models use.
        for spelling in [
            "name={\"오래된 열쇠\"}",
            "name=“오래된 열쇠”",
            "name = '오래된 열쇠'",
        ] {
            assert!(
                render(&format!("<Item {spelling}/>")).contains(KEY),
                "{spelling}"
            );
        }
        assert!(render("<Item name=\"a > b &quot;c&quot;\"/>").contains("a > b \\\"c\\\""));
    }

    #[test]
    fn html_and_code_are_left_alone() {
        for text in [
            "<div class=\"box\"><text>hi</text></div>",
            "```html\n<Item name=\"x\"/>\n```",
            "`<Box>a</Box>`",
        ] {
            assert_eq!(render(text), format!("{text:?}"));
            assert_eq!(event_text(text), text);
        }
    }

    #[test]
    fn every_streamed_prefix_is_drawable() {
        let text = "앞 <Item name=\"오래된 열쇠\" rarity=\"rare\">문양 <Badge>새것</Badge></Item> <Choice>받는다</Choice>";
        for (end, _) in text.char_indices().chain([(text.len(), ' ')]) {
            let out = show(&render_cards(&text[..end], &default_cards(), true));
            assert!(!out.contains('<') && !out.contains("name="), "{end}: {out}");
        }
        let open = render_cards("<Item name=\"오래된 열쇠\">문양이", &default_cards(), true);
        assert!(show(&open).ends_with("\"문양이\"]"));
    }

    #[test]
    fn parts_check_their_values() {
        assert_eq!(
            render("<Bar label=\"체력\" value=\"30\" max=\"100\" />"),
            "Gauge label=체력 max=100 value=30[]"
        );
        assert_eq!(
            render("<Bar value=\"many\" /><Bar value=\"1\" max=\"0\" /><Image /><Box></Box>"),
            ""
        );
        assert_eq!(
            render("<Choice>문을 연다</Choice><Choice value=\"뛴다\">도망</Choice>"),
            "Choice ->문을 연다[\"문을 연다\"] Choice value=뛴다 ->뛴다[\"도망\"]"
        );
    }

    #[test]
    fn parts_make_a_screen() {
        assert_eq!(
            render("<Box title=\"상태\"><Grid columns=\"2\"><Stat label=\"레벨\" value=\"3\"/><Gauge label=\"체력\" value=\"5\" max=\"9\"/><Stat label=\"없음\"/></Grid></Box>"),
            "Box title=상태[Grid columns=2[Stat label=레벨 value=3[] Gauge label=체력 max=9 value=5[]]]"
        );
        assert_eq!(
            render("<Table>\n| 물건 | 값 |\n|---|---|\n| 빵 | 3 |\n</Table>"),
            "Table[\"| 물건 | 값 |\\n|---|---|\\n| 빵 | 3 |\"]"
        );
        assert_eq!(
            render("<Fold title=\"뒷면\">이름</Fold><Button value=\"빵을 산다\">산다</Button><Stack style=\"x\" direction=\"row\">가</Stack>"),
            "Fold title=뒷면[\"이름\"] Button value=빵을 산다 ->빵을 산다[\"산다\"] Stack direction=row[\"가\"]"
        );
        let body = "<Box title=\"가게\"><Grid><Stat label=\"소지금\" value=\"40\"/><Gauge label=\"체력\" value=\"5\" max=\"9\"/></Grid><Table title=\"물건\">\n| 물건 | 값 |\n|:--|--:|\n| 빵 | 3 |\n</Table><Fold title=\"뒷면\">지워진 이름</Fold><Button>산다</Button></Box>";
        for words in [event_text(body), spoken_text(body)] {
            assert_eq!(
                words,
                "가게\n소지금 40 체력 5/9\n물건\n물건, 값\n빵, 3\n뒷면\n지워진 이름"
            );
        }
    }

    #[test]
    fn a_card_called_like_a_newer_part_stays_that_card() {
        let json = serde_json::json!({"tag":"Stat","attributes":[{"name":"hp"}],"template":"<Box><Stat label=\"HP\" value=\"{{hp}}\"/></Box>"});
        let card = parse_story_card(json.to_string().as_bytes()).unwrap();
        let shown = render_cards("<Stat hp=\"7\"/>", &[card], false);
        assert_eq!(show(&shown), "Box[Stat label=HP value=7[]]");
        assert_eq!(event_text("<Stat hp=\"7\"/>"), "Stat (hp: 7)");
    }

    #[test]
    fn words_for_memory_and_people() {
        let body = "그가 웃는다.\n<Item name=\"오래된 열쇠\" rarity=\"rare\">문양이 있다.</Item>\n<Choice>받는다</Choice><updateVar>{\"set\":{\"a\":1}}</updateVar>";
        assert_eq!(
            event_text(body),
            "그가 웃는다.\nItem (name: 오래된 열쇠, rarity: rare): 문양이 있다."
        );
        assert_eq!(
            spoken_text(body),
            "그가 웃는다.\n오래된 열쇠, rare: 문양이 있다."
        );
        assert_eq!(event_text("<Box>\n<Row><Text>빵</Text><Text>3000원</Text></Row>\n<Divider />\n<Bar label=\"포만감\" value=\"3\" max=\"5\"/></Box>"), "빵 3000원\n포만감 3/5");
    }

    #[test]
    fn hostile_input_stays_small() {
        let deep = "<Box>".repeat(80_000) + "x" + &"</Box>".repeat(80_000);
        render_cards(&deep, &[], false);
        event_text(&deep);
        let wide = render_cards(&"<Divider/>".repeat(5000), &[], false);
        assert!(wide.len() <= MAX_NODES + 1);
        render_cards(&"<A b=\"".repeat(20_000), &[], false);
    }

    #[test]
    fn card_files_are_checked() {
        for card in default_cards() {
            let json = serde_json::to_vec(&card).unwrap();
            assert_eq!(parse_story_card(&json).unwrap(), card);
        }
        let bad = |tag: &str, template: &str| {
            let json =
                serde_json::json!({"tag":tag,"attributes":[{"name":"a"}],"template":template});
            parse_story_card(json.to_string().as_bytes()).is_err()
        };
        assert!(!bad("Map", "<Box>{{a}}{{children}}</Box>"));
        assert!(bad("map", "{{a}}") && bad("Box", "{{a}}") && bad("Map", ""));
        assert!(bad("Map", "{{b}}") && bad("Map", "{{children}}{{children}}"));
        assert!(bad("Map", "<Item/>") && bad("Map", "<Box>{{a}}") && bad("Map", "{{a"));
        assert_eq!(default_cards()[0].prompt_line(),
            "<Item name=\"…\" rarity=\"…\">text</Item> — an object found, given, or examined, with what is seen on it; rarity: common, uncommon, rare, epic, or legendary");
    }
}
