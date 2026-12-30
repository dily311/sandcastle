//! The words of a phone profile, and rooms as files.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use story_core::{self as s, StoryCoreError::Domain, StoryTransaction as Tx};

use crate::{
    generation::{is_note, utility_prompts},
    ipc::phone_contract::{PhoneFeedRefreshV1, PhoneProfileWordsV1, ThreadExportFormatV1},
    media,
    story_store::StoryStore,
    tavern_io,
};

const MOST_ENTRIES: usize = 30;
const LONGEST_ENTRY: usize = 800;
const LONGEST_WORDS: usize = 200;
const FEED_CHANNEL: &str = "feed";
const FEED_LIKE: &str = "like";
const FEED_MAX_CONTACTS: usize = 12;
const FEED_LIVED_ENTRIES: usize = 10;
const FEED_ENTRY_CHARS: usize = 300;
const FEED_CARD_CHARS: usize = 600;
const FEED_EXISTING_POSTS: u32 = 15;
const FEED_MAX_POSTS: usize = 3;
const FEED_MAX_COMMENTS: usize = 5;
const FEED_MAX_LIKES: usize = 8;
const FEED_POST_CHARS: usize = 600;
const FEED_COMMENT_CHARS: usize = 300;

/// Asked for by a press, so it needs no switch. Nothing is saved here, and pictures are left alone.
pub async fn write_profile(store: &StoryStore, story: String, person: String, profile_id: String, model: Option<String>) -> s::Result<PhoneProfileWordsV1> {
    let chosen = media::asked(store, profile_id, model).await?;
    let prompts = utility_prompts(store, Some(story.clone())).await?;
    let told = store.db.execute_read(move |tx| about(tx, &story, &person)).await?;
    let system = prompts.phone_profile.replace("{{language}}", media::app_language(store));
    let raw = media::write_text(store, &chosen, system, told).await?;
    profile_in(&raw).ok_or(Domain("PROFILE_UNREADABLE"))
}
/// Someone's card, and only what they lived through themselves.
fn about(tx: &Tx<'_>, story: &str, person: &str) -> s::Result<String> {
    let card = media::card_words(&s::person(tx, person)?);
    let lived = s::lived_by(tx, story, person, MOST_ENTRIES, |e| !is_note(e))?;
    let lines = lived.iter().map(|e| {
        let name = e.actor_name.as_deref().unwrap_or("Narration");
        let words: String = tavern::event_text(&e.body).chars().take(LONGEST_ENTRY).collect();
        format!("{name}: {words}")
    });
    let lines = lines.collect::<Vec<_>>().join("\n");
    Ok(match lines.is_empty() {
        true => card,
        false => format!("{card}\n\n[Lately]\n{lines}"),
    })
}
/// Reads each field by itself, so that a broken one does not cost the others.
pub(crate) fn profile_in(raw: &str) -> Option<PhoneProfileWordsV1> {
    let [status, note, song_title, song_artist] = ["status", "note", "songTitle", "songArtist"].map(|name| field(raw, name));
    let found = [&status, &note, &song_title, &song_artist].iter().any(|x| x.is_some());
    found.then_some(PhoneProfileWordsV1 {
        status,
        note,
        song_title,
        song_artist,
    })
}
fn field(raw: &str, name: &str) -> Option<String> {
    raw.match_indices(name).find_map(|(at, _)| {
        let quote = |c: char| c == '"' || c == '\'';
        let rest = raw[at + name.len()..].trim_start_matches(quote).trim_start().strip_prefix(':')?.trim_start();
        let open = rest.chars().next().filter(|c| quote(*c))?;
        let mut words = String::new();
        let mut chars = rest[1..].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next()? {
                    'n' => words.push('\n'),
                    'u' => {
                        let code: String = chars.by_ref().take(4).collect();
                        words.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                    }
                    other => words.push(other),
                },
                c if c == open => break,
                c => words.push(c),
            }
        }
        let words: String = words.trim().chars().take(LONGEST_WORDS).collect();
        (!words.is_empty()).then_some(words)
    })
}

struct FeedContext {
    persona_id: String,
    /// `(person_id, name)` of visible non-persona contacts in this story.
    contacts: Vec<(String, String)>,
    prompt: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FeedPlan {
    pub posts: Vec<(String, String)>,
    pub comments: Vec<(i64, String, String)>,
    pub likes: Vec<(i64, String)>,
}

/// Asked for by a press. Generates new posts, comments, and likes from visible contacts.
pub async fn refresh_feed(
    store: &StoryStore,
    story: String,
    profile_id: String,
    model: Option<String>,
    fence: s::VisibilityFence,
) -> s::Result<PhoneFeedRefreshV1> {
    let _one_at_a_time = store.coordinator.lock(&format!("feed:{story}")).await;
    let id = story.clone();
    let Some(mut context) = store.db.execute_read(move |tx| feed_context(tx, &id, fence)).await? else {
        return Ok(PhoneFeedRefreshV1::default());
    };
    let chosen = media::asked(store, profile_id, model).await?;
    let prompts = utility_prompts(store, Some(story.clone())).await?;
    let system = prompts.phone_feed.replace("{{language}}", media::app_language(store));
    let prompt = std::mem::take(&mut context.prompt);
    let raw = media::write_text(store, &chosen, system, prompt).await?;
    let plan = feed_in(&raw).ok_or(Domain("FEED_UNREADABLE"))?;
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| apply_feed_plan(tx, hook.as_ref(), &story, fence, &context, plan))
        .await
}

fn hidden_contacts(meta_json: &str) -> (bool, BTreeSet<String>) {
    let meta: Value = serde_json::from_str(meta_json).unwrap_or_default();
    let daily = meta["daily"].as_bool() == Some(true);
    let hidden = meta["contacts"]["hidden"]
        .as_array()
        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    (daily, hidden)
}

fn feed_context(tx: &Tx<'_>, story: &str, fence: s::VisibilityFence) -> s::Result<Option<FeedContext>> {
    fence.check(tx)?;
    let record = s::story(tx, story)?;
    let Some(persona_id) = s::active_persona(tx, story)? else {
        return Ok(None);
    };
    let persona = s::person(tx, &persona_id)?;
    let (daily, hidden) = hidden_contacts(&record.meta_json);
    let cast = s::list_cast(tx, story)?;
    let mut contacts = Vec::new();
    let mut sections = Vec::new();
    for member in cast {
        if member.kind == "persona" || (daily && hidden.contains(&member.person_id)) {
            continue;
        }
        let Ok(person) = s::person(tx, &member.person_id) else {
            continue;
        };
        if contacts.len() < FEED_MAX_CONTACTS {
            let card: String = media::card_words(&person).chars().take(FEED_CARD_CHARS).collect();
            let lived = s::lived_by(tx, story, &person.id, FEED_LIVED_ENTRIES, |e| !is_note(e))?;
            let lines: Vec<String> = lived
                .iter()
                .map(|e| {
                    let name = e.actor_name.as_deref().unwrap_or("Narration");
                    let words: String = tavern::event_text(&e.body).chars().take(FEED_ENTRY_CHARS).collect();
                    format!("{name}: {words}")
                })
                .collect();
            let section = if lines.is_empty() {
                format!("### {}\n{}", person.name, card)
            } else {
                format!("### {}\n{}\n[Lately]\n{}", person.name, card, lines.join("\n"))
            };
            sections.push(section);
        }
        contacts.push((person.id, person.name));
    }
    if contacts.is_empty() {
        return Ok(None);
    }
    let mut names: BTreeMap<String, String> = contacts.iter().cloned().collect();
    names.insert(persona.id.clone(), persona.name.clone());
    let posts = s::sns_list_feed(tx, story, FEED_CHANNEL, std::slice::from_ref(&persona_id), FEED_EXISTING_POSTS)?;
    let feed_lines: Vec<String> = posts
        .iter()
        .map(|post| {
            let who = post
                .event
                .actor_id
                .as_deref()
                .and_then(|id| names.get(id).map(String::as_str))
                .or(post.event.actor_name.as_deref())
                .unwrap_or("Unknown");
            let body: String = tavern::event_text(&post.event.body).chars().take(FEED_ENTRY_CHARS).collect();
            let mut block = format!("#{} {who}: {body}", post.event.seq);
            if let Some(likers) = post.reactions.get(FEED_LIKE) {
                if !likers.is_empty() {
                    let who_liked: Vec<&str> = likers.iter().filter_map(|id| names.get(id).map(String::as_str)).collect();
                    if !who_liked.is_empty() {
                        block.push_str(&format!("\n  Likes: {}", who_liked.join(", ")));
                    }
                }
            }
            for comment in post.comments.iter().take(5) {
                let by = comment
                    .event
                    .actor_id
                    .as_deref()
                    .and_then(|id| names.get(id).map(String::as_str))
                    .or(comment.event.actor_name.as_deref())
                    .unwrap_or("Unknown");
                let text: String = tavern::event_text(&comment.event.body).chars().take(FEED_COMMENT_CHARS).collect();
                block.push_str(&format!("\n  Comment by {by}: {text}"));
            }
            block
        })
        .collect();
    let current_feed = if feed_lines.is_empty() { "(empty)".to_owned() } else { feed_lines.join("\n") };
    let prompt = format!(
        "[User]\n{}\n\n[Contacts]\n{}\n\n[Current Feed]\n{}",
        persona.name,
        sections.join("\n\n"),
        current_feed
    );
    Ok(Some(FeedContext { persona_id, contacts, prompt }))
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let mut start = None;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in raw.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(idx);
                }
                depth += 1;
            }
            '}' => {
                if depth == 0 {
                    continue;
                }
                depth -= 1;
                if depth == 0 {
                    let from = start?;
                    return Some(&raw[from..=idx]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_seq(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().trim_start_matches('#').parse::<i64>().ok())
        .filter(|&seq| seq > 0)
}

fn clean_text(value: &Value, max_chars: usize) -> Option<String> {
    let text: String = value.as_str()?.trim().chars().take(max_chars).collect();
    (!text.is_empty()).then_some(text)
}

pub(crate) fn feed_in(raw: &str) -> Option<FeedPlan> {
    let slice = extract_json_object(raw)?;
    let root: Value = serde_json::from_str(slice).ok()?;
    let obj = root.as_object()?;
    let mut plan = FeedPlan::default();
    if let Some(items) = obj.get("posts").and_then(Value::as_array) {
        for item in items.iter().take(FEED_MAX_POSTS) {
            if let (Some(author), Some(body)) = (
                item.get("author").and_then(|v| clean_text(v, LONGEST_WORDS)),
                item.get("body").and_then(|v| clean_text(v, FEED_POST_CHARS)),
            ) {
                plan.posts.push((author, body));
            }
        }
    }
    if let Some(items) = obj.get("comments").and_then(Value::as_array) {
        for item in items.iter().take(FEED_MAX_COMMENTS) {
            if let (Some(seq), Some(author), Some(body)) = (
                item.get("postSeq").and_then(parse_seq),
                item.get("author").and_then(|v| clean_text(v, LONGEST_WORDS)),
                item.get("body").and_then(|v| clean_text(v, FEED_COMMENT_CHARS)),
            ) {
                plan.comments.push((seq, author, body));
            }
        }
    }
    if let Some(items) = obj.get("likes").and_then(Value::as_array) {
        for item in items.iter().take(FEED_MAX_LIKES) {
            if let (Some(seq), Some(author)) = (
                item.get("postSeq").and_then(parse_seq),
                item.get("author").and_then(|v| clean_text(v, LONGEST_WORDS)),
            ) {
                plan.likes.push((seq, author));
            }
        }
    }
    if plan.posts.is_empty() && plan.comments.is_empty() && plan.likes.is_empty() {
        return None;
    }
    Some(plan)
}

fn resolve_contact<'a>(contacts: &'a [(String, String)], who: &str) -> Option<&'a str> {
    let trimmed = who.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((id, _)) = contacts.iter().find(|(_, name)| name == trimmed) {
        return Some(id.as_str());
    }
    let lowered = trimmed.to_lowercase();
    contacts
        .iter()
        .find(|(id, name)| name.trim().to_lowercase() == lowered || id == trimmed)
        .map(|(id, _)| id.as_str())
}

fn apply_feed_plan(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    story: &str,
    fence: s::VisibilityFence,
    context: &FeedContext,
    plan: FeedPlan,
) -> s::Result<PhoneFeedRefreshV1> {
    fence.check(tx)?;
    if s::active_persona(tx, story)?.as_deref() != Some(context.persona_id.as_str()) {
        return Err(s::STALE_VISIBILITY_EPOCH);
    }
    let cast = s::non_persona_cast(tx, story)?;
    let contacts: Vec<(String, String)> = context.contacts.iter().filter(|(id, _)| cast.contains(id)).cloned().collect();
    if contacts.is_empty() {
        return Ok(PhoneFeedRefreshV1::default());
    }
    let mut audience = Vec::with_capacity(contacts.len() + 1);
    audience.push(context.persona_id.clone());
    audience.extend(contacts.iter().map(|(id, _)| id.clone()));

    let existing: BTreeMap<i64, s::SnsFeedPost> = s::sns_list_feed(tx, story, FEED_CHANNEL, std::slice::from_ref(&context.persona_id), 50)?
        .into_iter()
        .map(|post| (post.event.seq, post))
        .collect();

    let mut out = PhoneFeedRefreshV1::default();
    for (author, body) in plan.posts {
        let Some(actor_id) = resolve_contact(&contacts, &author) else {
            continue;
        };
        s::authorize_write_audience(tx, story, FEED_CHANNEL, Some(actor_id), &audience)?;
        s::sns_create_post(
            tx,
            s::SnsPostInput {
                story_id: story.to_owned(),
                channel: FEED_CHANNEL.into(),
                actor_id: actor_id.to_owned(),
                audience_ids: audience.clone(),
                body,
                tags: vec![],
                repost_of_seq: None,
                at_ms: None,
            },
        )?;
        out.posts += 1;
    }

    for (post_seq, author, body) in plan.comments {
        let Some(actor_id) = resolve_contact(&contacts, &author) else {
            continue;
        };
        if !existing.contains_key(&post_seq) {
            continue;
        }
        s::authorize_write_audience(tx, story, FEED_CHANNEL, Some(actor_id), &audience)?;
        s::authorize_event_access(tx, story, post_seq)?;
        s::sns_create_comment(
            tx,
            s::SnsCommentInput {
                story_id: story.to_owned(),
                channel: FEED_CHANNEL.into(),
                parent_event_seq: post_seq,
                actor_id: actor_id.to_owned(),
                audience_ids: audience.clone(),
                body,
                at_ms: None,
            },
        )?;
        out.comments += 1;
    }

    let mut liked_now = BTreeSet::new();
    for (post_seq, author) in plan.likes {
        let Some(actor_id) = resolve_contact(&contacts, &author) else {
            continue;
        };
        let Some(post) = existing.get(&post_seq) else {
            continue;
        };
        if !post.event.audience_ids.iter().any(|id| id == actor_id) {
            continue;
        }
        let already = post.reactions.get(FEED_LIKE).is_some_and(|actors| actors.iter().any(|id| id == actor_id));
        if already || !liked_now.insert((post_seq, actor_id.to_owned())) {
            continue;
        }
        s::sns_toggle_reaction(tx, hook, story, post_seq, actor_id, FEED_LIKE)?;
        out.reactions += 1;
    }

    if out.posts == 0 && out.comments == 0 && out.reactions == 0 {
        return Err(Domain("FEED_UNREADABLE"));
    }
    Ok(out)
}

/// One room as a file: its name, and what was said in it.
pub fn export_room(tx: &Tx<'_>, story: &str, channel: &str, format: ThreadExportFormatV1) -> s::Result<(String, String)> {
    let record = s::story(tx, story)?;
    let title = tx
        .prepare("SELECT title FROM story_threads WHERE story_id=? AND channel=? AND deleted_at IS NULL")?
        .query_map([story, channel], |r| r.get::<_, String>(0))?
        .next()
        .ok_or(Domain("THREAD_NOT_FOUND"))??;
    let title = Some(title).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| record.title.clone());
    let sight = s::authorize_visibility_scope(tx, story, Some(channel), None)?;
    let mut events = vec![];
    s::walk(tx, story, Some(channel), &sight.viewers, (1, i64::MAX), false, |e| {
        if sight.sees(&e) {
            events.push(e);
        }
        Ok(true)
    })?;
    events.retain(|e| !is_note(e));
    let heading = match format {
        ThreadExportFormatV1::Jsonl => {
            let log = tavern_io::chat_log(tx, &record, events, false)?;
            let text = tavern::export_chat_jsonl(&log).map_err(|_| Domain("TAVERN_EXPORT_ERROR"))?;
            return Ok((title, text));
        }
        ThreadExportFormatV1::Md => format!("# {title}"),
        ThreadExportFormatV1::Txt => title.clone(),
    };
    let said = events.iter().map(|e| {
        let at = s::local_time(e.at_ms).map(|t| t.format("%Y-%m-%d %H:%M").to_string());
        let (at, name) = (at.unwrap_or_default(), e.actor_name.as_deref().unwrap_or_default());
        match format {
            ThreadExportFormatV1::Md => format!("**{name}** {at}\n\n{}", tavern::strip_variables(&e.body)),
            _ => format!("[{at}] {name}: {}", tavern::event_text(&e.body)),
        }
    });
    let between = if format == ThreadExportFormatV1::Md { "\n\n" } else { "\n" };
    let said = said.collect::<Vec<_>>().join(between);
    Ok((title, format!("{heading}\n\n{said}\n")))
}
