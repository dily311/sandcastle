use super::*;
use memory_core::{extract, Mutation};
use std::collections::BTreeSet;

async fn write<T: Send + 'static>(
    ctx: &Context,
    f: impl FnOnce(&story_core::StoryTransaction) -> Result<T> + Send + 'static,
) -> T {
    // Two decisions never fall on the same millisecond.
    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
    ctx.db.execute_write(f).await.unwrap()
}
/// What pressing "organize memories" would do, with what the model answers. False when there is
/// nothing left to read, and so nothing to pay for.
async fn organize(ctx: &Context, facts: &[(&str, &str)]) -> bool {
    let facts: Vec<_> = facts
        .iter()
        .map(|(key, title)| json!({"kind":"event","fact_key":key,"title":title}))
        .collect();
    let answer = json!({"world_facts":facts,"episode":{"title":"t","summary":"s"}}).to_string();
    write(ctx, move |tx| {
        let Ok(span) = extract::select_span(tx, "s", "scene", None, None) else {
            return Ok(false);
        };
        extract::apply(tx, &span, extract::parse_extraction_json(&answer)?, true)?;
        Ok(true)
    })
    .await
}
async fn change(ctx: &Context, key: &'static str, how: Mutation) {
    write(ctx, move |tx| {
        let all = memory_core::winners_including_deleted(tx, "s", Some("world_fact"))?;
        let fact = all.iter().find(|v| v.key2.as_deref() == Some(key)).unwrap();
        memory_core::mutate_item(tx, "s", "world_fact", &fact.id, how)?;
        Ok(())
    })
    .await
}
/// The facts of a story as the person sees them.
async fn facts(ctx: &Context, story: &str) -> BTreeSet<(String, String, bool)> {
    let story = story.to_owned();
    ctx.db
        .execute_read(move |tx| {
            let all = memory_core::list_memories(tx, &story, &["a".into()], false, false)?;
            let facts = all.world_facts.into_iter();
            Ok(facts.map(|f| (f.fact_key, f.title, f.pinned)).collect())
        })
        .await
        .unwrap()
}
fn told(list: &[(&str, &str, bool)]) -> BTreeSet<(String, String, bool)> {
    let own = |&(key, title, pinned): &(&str, &str, bool)| (key.into(), title.into(), pinned);
    list.iter().map(own).collect()
}
async fn exchange(a: &Context, b: &Context, target: &FolderTarget, rounds: usize) -> Vec<Value> {
    let mut last = vec![];
    for _ in 0..rounds {
        last = vec![
            sync(a, target, "full", false).await.unwrap(),
            sync(b, target, "full", false).await.unwrap(),
        ];
    }
    last
}
const CONFLICTS: &str = "SELECT count(*) FROM sync_merge_records WHERE event_uid LIKE 'memory:%'";

#[tokio::test]
async fn regression_chapter_expires_an_already_synced_note() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    write(&a, |tx| {
        let ev = story_core::append_event(
            tx,
            story_core::AppendEventInput {
                story_id: "s".into(),
                uid: None,
                actor_id: None,
                channel: "scene".into(),
                kind: "assistant".into(),
                body: "Wait. <note kind='intent' key='plan'>Old plan</note>".into(),
                audience_ids: vec!["a".into()],
                at_ms: None,
                place: None,
                meta_json: None,
            },
        )?;
        memory_core::apply_event_notes(tx, &ev)?;
        Ok(())
    })
    .await;
    exchange(&a, &b, &t, 2).await;
    let notes = |tx: &Transaction| -> Result<usize> {
        Ok(memory_core::list_memories(tx, "s", &[], false, false)?
            .short_term_notes
            .len())
    };
    assert_eq!(b.db.execute_read(notes).await.unwrap(), 1);
    write(&a, |tx| {
        let (_, expired) = story_core::split_chapter(
            tx,
            &memory_core::MemoryMutationHook,
            "s",
            2,
            "Next",
            vec!["a".into()],
            false,
        )?;
        assert_eq!(expired, 1);
        Ok(())
    })
    .await;
    let last = exchange(&a, &b, &t, 3).await;
    for ctx in [&a, &b] {
        assert_eq!(
            count(ctx, "SELECT count(*) FROM event WHERE kind='chapter'").await,
            1
        );
        assert_eq!(ctx.db.execute_read(notes).await.unwrap(), 0);
    }
    assert!(last.iter().all(|r| r["piecesSent"] == 0));
}

#[tokio::test]
async fn memories_and_what_was_decided_about_them_reach_the_other_device() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    say(&a, 1, 5).await;
    assert!(organize(&a, &[("one", "raw"), ("two", "gone"), ("three", "kept")]).await);
    exchange(&a, &b, &t, 1).await;
    change(&a, "one", Mutation::Edit("mine".into())).await;
    change(&a, "two", Mutation::Suppress).await;
    change(&a, "three", Mutation::Pin).await;
    write(&a, |tx| {
        tx.execute_batch("INSERT INTO memory_generation_usages SELECT 's',2,0,'world_fact',id,title,'' FROM world_facts WHERE title='mine'")?;
        Ok(())
    })
    .await;
    let quiet = exchange(&a, &b, &t, 3).await;
    let expected = told(&[("one", "mine", false), ("three", "kept", true)]);
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, expected);
        // Nothing to read again, so nothing to pay for.
        assert!(!organize(ctx, &[("one", "again")]).await);
        assert_eq!(count(ctx, CONFLICTS).await, 0);
        assert_eq!(
            count(ctx, "SELECT count(*) FROM memory_generation_usages u JOIN world_facts f ON f.id=u.memory_id").await,
            1
        );
    }
    for result in quiet {
        assert!(result["pushedBundleSha256"].is_null(), "{result}");
        assert_eq!(result["piecesSent"], 0);
    }
    // A change of mind travels too.
    change(&b, "two", Mutation::Unsuppress).await;
    change(&b, "three", Mutation::Unpin).await;
    exchange(&a, &b, &t, 2).await;
    let expected = told(&[
        ("one", "mine", false),
        ("two", "gone", false),
        ("three", "kept", false),
    ]);
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, expected);
    }
}

#[tokio::test]
async fn the_later_of_two_edits_is_kept_and_told_about() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    assert!(organize(&a, &[("one", "raw")]).await);
    exchange(&a, &b, &t, 1).await;
    change(&b, "one", Mutation::Edit("earlier".into())).await;
    change(&a, "one", Mutation::Edit("later".into())).await;
    exchange(&a, &b, &t, 3).await;
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, told(&[("one", "later", false)]));
        assert_eq!(count(ctx, CONFLICTS).await, 1);
    }
}

#[tokio::test]
async fn an_edit_beats_the_ai_whichever_arrives_first() {
    for edited_first in [true, false] {
        let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
        assert!(organize(&a, &[("one", "raw")]).await);
        exchange(&a, &b, &t, 1).await;
        say(&a, 1, 2).await;
        sync(&a, &t, "full", false).await.unwrap();
        sync(&b, &t, "pull_only", false).await.unwrap();
        change(&a, "one", Mutation::Edit("mine".into())).await;
        assert!(organize(&b, &[("one", "by the AI")]).await);
        match edited_first {
            true => exchange(&a, &b, &t, 3).await,
            false => exchange(&b, &a, &t, 3).await,
        };
        for ctx in [&a, &b] {
            assert_eq!(facts(ctx, "s").await, told(&[("one", "mine", false)]));
            assert_eq!(count(ctx, CONFLICTS).await, 0);
        }
    }
}

#[tokio::test]
async fn both_reading_the_same_entries_leaves_one_reading_and_every_decision() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    say(&a, 1, 5).await;
    exchange(&a, &b, &t, 1).await;
    assert!(organize(&a, &[("harbour", "by a"), ("a-only", "a")]).await);
    assert!(organize(&b, &[("the harbour", "by b"), ("b-only", "b")]).await);
    change(&b, "b-only", Mutation::Pin).await;
    exchange(&a, &b, &t, 3).await;
    let expected = told(&[
        ("harbour", "by a", false),
        ("a-only", "a", false),
        ("b-only", "b", true),
    ]);
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, expected);
        assert!(!organize(ctx, &[]).await);
    }
}

#[tokio::test]
async fn memories_stay_with_the_branch_they_were_made_in() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    assert!(organize(&a, &[("shared", "before")]).await);
    exchange(&a, &b, &t, 1).await;
    say(&a, 1, 3).await;
    say(&b, 11, 13).await;
    assert!(organize(&a, &[("a", "on a")]).await);
    assert!(organize(&b, &[("b", "on b")]).await);
    exchange(&a, &b, &t, 3).await;
    let branch = |tx: &Transaction| -> Result<String> {
        Ok(tx.query_row("SELECT id FROM story WHERE parent_id='s'", [], |r| r.get(0))?)
    };
    let fork = a.db.execute_read(branch).await.unwrap();
    assert_eq!(fork, b.db.execute_read(branch).await.unwrap());
    for ctx in [&a, &b] {
        let shared = ("shared", "before", false);
        assert_eq!(facts(ctx, "s").await, told(&[shared, ("a", "on a", false)]));
        assert_eq!(
            facts(ctx, &fork).await,
            told(&[shared, ("b", "on b", false)])
        );
    }
}

#[tokio::test]
async fn synced_metadata_preserves_memories_and_extraction_progress() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    assert!(organize(&a, &[("one", "raw")]).await);
    exchange(&a, &b, &t, 2).await;
    let before = write(&a, |tx| Ok(story_core::story(tx, "s")?.cache_epoch)).await;
    write(&b, |tx| {
        let edit =
            story_core::EventMutation::EditMeta(r#"{"stage":{"expression":"happy"}}"#.into());
        story_core::mutate_event(tx, &memory_core::MemoryMutationHook, "s", 1, edit)?;
        Ok(())
    })
    .await;
    exchange(&a, &b, &t, 2).await;
    write(&a, move |tx| {
        let event = story_core::winner(tx, "s", 1)?;
        assert!(event.meta_json.contains("happy"));
        assert_eq!(story_core::story(tx, "s")?.cache_epoch, before);
        Ok(())
    })
    .await;
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, told(&[("one", "raw", false)]));
        assert!(!organize(ctx, &[]).await);
    }
}

#[tokio::test]
async fn an_entry_changed_later_takes_its_memories_along() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    assert!(organize(&a, &[("one", "raw")]).await);
    exchange(&a, &b, &t, 1).await;
    write(&b, |tx| {
        let edit = story_core::EventMutation::EditBody("other".into());
        story_core::mutate_event(tx, &memory_core::MemoryMutationHook, "s", 1, edit)?;
        Ok(())
    })
    .await;
    exchange(&a, &b, &t, 3).await;
    for ctx in [&a, &b] {
        assert_eq!(facts(ctx, "s").await, told(&[]));
    }
    assert!(organize(&a, &[("one", "new")]).await);
    exchange(&a, &b, &t, 2).await;
    assert_eq!(facts(&b, "s").await, told(&[("one", "new", false)]));
}

#[tokio::test]
async fn what_one_person_knows_stays_theirs() {
    let ([(_h1, a), (_h2, b)], _remote, t) = pair().await;
    write(&a, |tx| {
        tx.execute_batch("INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('yuna','character','Yuna',1,1),('minji','character','Minji',1,1);
            INSERT INTO story_cast VALUES('s','yuna',1),('s','minji',1);")?;
        story_core::append_event(tx, story_core::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            actor_id: Some("yuna".into()),
            channel: "scene".into(),
            kind: "assistant".into(),
            body: "secret".into(),
            audience_ids: vec!["a".into(), "yuna".into()],
            at_ms: None,
            meta_json: None,
            place: None,
        })?;
        memory_core::upsert_character_memory(tx, memory_core::CharacterMemoryInput {
            story_id: "s".into(),
            owner_id: "yuna".into(),
            topic_key: "secret".into(),
            summary: "only hers".into(),
            origin_seq: Some(2),
            is_private: true,
            ..Default::default()
        })?;
        Ok(())
    })
    .await;
    exchange(&a, &b, &t, 2).await;
    for (viewer, known) in [("yuna", 1), ("minji", 0)] {
        let all = b.db.execute_read(move |tx| {
            memory_core::list_memories(tx, "s", &[viewer.into()], false, false)
        });
        assert_eq!(
            all.await.unwrap().character_memories.len(),
            known,
            "{viewer}"
        );
    }
}
