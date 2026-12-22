//! What lists of stories say about each: its last words, and how long it is.

use story_core::{self as s, StoryTransaction as Tx};

/// Messages looked at before giving up on finding words. Pictures and variable blocks have none.
const LOOK_BACK: u32 = 5;

/// Only what the story's persona saw. Empty when nothing was said yet.
pub fn last_words(tx: &Tx<'_>, story: &str) -> s::Result<String> {
    let viewers: Vec<String> = s::story(tx, story)?.persona_id.into_iter().collect();
    let page = s::timeline_page(tx, story, Some("scene"), &viewers, None, None, LOOK_BACK)?;
    let words = |e: &s::EventRecord| crate::notify::preview_message(&tavern::spoken_text(&e.body)).replace('*', "");
    Ok(page
        .events
        .iter()
        .rev()
        .filter(|e| e.kind != s::CAUGHT_UP)
        .map(words)
        .find(|text| !text.is_empty())
        .unwrap_or_default())
}

/// Entries the persona saw, and how many of them came before the story left its parent.
pub fn length(tx: &Tx<'_>, id: &str) -> s::Result<(u32, Option<u32>)> {
    let story = s::story(tx, id)?;
    let viewers: Vec<String> = story.persona_id.into_iter().collect();
    let notes = [
        s::CAUGHT_UP,
        crate::generation::prompt::CHAPTER,
        crate::media::ILLUSTRATION,
        crate::variables::KIND,
    ];
    let seqs: Vec<i64> = s::timeline(tx, id, None, &viewers, u32::MAX)?
        .events
        .iter()
        .filter(|e| !notes.contains(&e.kind.as_str()))
        .map(|e| e.seq)
        .collect();
    let until = |last: i64| seqs.iter().filter(|seq| **seq <= last).count() as u32;
    Ok((seqs.len() as u32, story.fork_seq.map(until)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story_store::StoryStore;

    #[tokio::test]
    async fn shows_the_last_words_the_persona_saw() {
        let dir = tempfile::tempdir().unwrap();
        let store = StoryStore::open_file(dir.path()).unwrap();
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','나','persona',0,0),('y','유나','character',0,0);
                     INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','me',0,0,0);",
                )?;
                assert_eq!(last_words(tx, "s")?, "");
                s::add_cast_member(tx, "s", "me")?;
                s::add_cast_member(tx, "s", "y")?;
                assert_eq!(s::all_casts(tx)?, [("s".to_owned(), "y".to_owned())], "the persona is not a character");
                let say = |body: &str, seen_by: &[&str]| {
                    s::append_event(
                        tx,
                        s::AppendEventInput {
                            story_id: "s".into(),
                            uid: None,
                            channel: "scene".into(),
                            kind: "assistant".into(),
                            actor_id: Some("y".into()),
                            place: None,
                            body: body.into(),
                            audience_ids: seen_by.iter().map(|x| (*x).into()).collect(),
                            at_ms: None,
                            meta_json: None,
                        },
                    )
                };
                say("*등대 불이 켜진다.*\n<Item name=\"열쇠\">차갑다.</Item>", &["me", "y"])?;
                say("<updateVar>{\"set\":{\"a\":1}}</updateVar>", &["me", "y"])?;
                say("혼자만의 비밀", &["y"])?;
                assert_eq!(last_words(tx, "s")?, "등대 불이 켜진다. 열쇠: 차갑다.");
                assert_eq!(length(tx, "s")?, (2, None), "the secret is not the persona's to count");
                Ok(())
            })
            .await
            .unwrap();
    }
}
