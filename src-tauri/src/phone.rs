//! The words of a phone profile, and rooms as files.

use story_core::{self as s, StoryCoreError::Domain, StoryTransaction as Tx};

use crate::{
    generation::{is_note, utility_prompts},
    ipc::phone_contract::{PhoneProfileWordsV1, ThreadExportFormatV1},
    media,
    story_store::StoryStore,
    tavern_io,
};

const MOST_ENTRIES: usize = 30;
const LONGEST_ENTRY: usize = 800;
const LONGEST_WORDS: usize = 200;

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
