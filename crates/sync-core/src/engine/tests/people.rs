//! People leave stories, and one phone is used on two devices. The other device hears of all of it.
use super::*;

fn words(
    story: &str,
    who: &str,
    channel: &str,
    audience: &[&str],
    body: &str,
) -> story_core::AppendEventInput {
    story_core::AppendEventInput {
        story_id: story.into(),
        uid: None,
        actor_id: Some(who.into()),
        channel: channel.into(),
        kind: "assistant".into(),
        body: body.into(),
        audience_ids: audience.iter().map(|x| x.to_string()).collect(),
        at_ms: None,
        meta_json: None,
        place: None,
    }
}
/// The phone of A, with a room for Yuna and one for Minji.
fn phone(tx: &Transaction) -> Result<()> {
    tx.execute_batch(
        "INSERT INTO person(id,kind,name,created_at,updated_at)
         VALUES('y','character','Yuna',1,1),('n','character','Minji',1,1)",
    )?;
    story_core::create_story(
        tx,
        story_core::CreateStoryInput {
            id: Some("daily-a".into()),
            title: "일상 폰".into(),
            persona_id: Some("a".into()),
            clock_driver: "realtime".into(),
            initial_clock_at_ms: 0,
            clock_cap_hours: None,
            meta_json: Some(r#"{"daily":true}"#.into()),
        },
    )?;
    for who in ["y", "n"] {
        let room = story_core::upsert_thread(
            tx,
            story_core::ThreadInput {
                id: None,
                story_id: "daily-a".into(),
                channel: "dm:new".into(),
                kind: "dm".into(),
                title: who.into(),
                participants: vec!["a".into(), who.into()],
                muted: false,
            },
        )?;
        let hello = words("daily-a", who, &room.input.channel, &["a", who], "안녕");
        story_core::append_event(tx, hello)?;
    }
    Ok(())
}
fn room(tx: &Transaction, who: &str) -> Result<String> {
    Ok(tx.query_row(
        "SELECT channel FROM story_threads WHERE story_id='daily-a' AND title=?",
        [who],
        |r| r.get(0),
    )?)
}
/// What "만나서 이야기 시작" does: a branch of the phone, without those who do not come along.
fn meet_yuna(tx: &Transaction) -> Result<String> {
    let tip = story_core::tip_seq(tx, "daily-a")?;
    let met = story_core::fork_story(tx, "daily-a", Some(tip), "유나와 만남")?.id;
    story_core::remove_cast_member(tx, &met, "n")?;
    story_core::append_event(tx, words(&met, "y", "scene", &["a", "y"], "왔구나"))?;
    Ok(met)
}
fn cast(tx: &Transaction, story: &str) -> Result<Vec<String>> {
    let cast = story_core::list_cast(tx, story)?;
    Ok(cast.into_iter().map(|c| c.name).collect())
}
async fn write<T: Send + 'static>(
    ctx: &Context,
    f: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
) -> T {
    ctx.db.execute_write(f).await.unwrap()
}
async fn both(a: &Context, b: &Context, target: &FolderTarget, rounds: usize) {
    for _ in 0..rounds {
        for ctx in [a, b] {
            sync(ctx, target, "full", false).await.unwrap();
        }
    }
}

#[tokio::test]
async fn a_story_that_began_on_the_phone_reaches_the_other_device() {
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    write(&a, phone).await;
    both(&a, &b, &target, 1).await;
    let met = write(&a, meet_yuna).await;
    write(&a, |tx| {
        crate::tests::append(tx, "s", "later words").map(drop)
    })
    .await;
    both(&a, &b, &target, 1).await;
    let seen = b.db.execute_read(move |tx| {
        let said = story_core::timeline(tx, &met, None, &[], 9)?.events;
        let said = said.into_iter().map(|e| e.body).collect::<Vec<_>>();
        Ok((said, cast(tx, &met)?))
    });
    let (said, cast) = seen.await.unwrap();
    assert_eq!(said, ["안녕", "안녕", "왔구나"]);
    assert_eq!(cast, ["A", "Yuna"]);
    assert_eq!(
        count(&b, "SELECT count(*) FROM event WHERE body='later words'").await,
        1
    );
}

/// Taken out of the story, or deleted for good. A room nobody wrote in keeps no person alive.
#[tokio::test]
async fn people_who_are_gone_keep_no_device_and_no_backup_out() {
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    write(&a, |tx| {
        phone(tx)?;
        story_core::add_cast_member(tx, "s", "y")?;
        story_core::append_event(tx, words("s", "y", "scene", &["a", "y"], "잘 있어"))?;
        story_core::remove_cast_member(tx, "s", "y")?;
        story_core::append_event(tx, words("s", "n", "scene", &["a", "n"], "나도 갈게"))?;
        tx.execute_batch("INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('q','character','Quiet',1,1)")?;
        story_core::upsert_thread(
            tx,
            story_core::ThreadInput {
                id: None,
                story_id: "s".into(),
                channel: "dm:new".into(),
                kind: "dm".into(),
                title: "q".into(),
                participants: vec!["a".into(), "q".into()],
                muted: false,
            },
        )?;
        for id in ["n", "q"] {
            story_core::soft_delete(tx, "person", id)?;
            let key = story_core::TrashKey {
                entity_kind: "person".into(),
                id: id.into(),
            };
            story_core::purge_trash_item(tx, &memory_core::MemoryMutationHook, &key)?;
        }
        Ok(())
    })
    .await;
    both(&a, &b, &target, 1).await;
    let farewells = "SELECT count(*) FROM event WHERE body IN ('잘 있어','나도 갈게')";
    assert_eq!(count(&b, farewells).await, 2);

    let files = tempdir().unwrap();
    let file = files.path().join("all.scbackup");
    let home = a.data_dir.clone();
    let taken = a
        .db
        .execute_control_write(move |tx| crate::backup::snapshot(tx, &home, &Default::default()));
    crate::backup::export(taken.await.unwrap(), &a.data_dir, &file, None).unwrap();
    let (_h3, c) = device();
    let archive = crate::backup::read(&c.data_dir, &file, None).unwrap();
    write(&c, move |tx| crate::backup::merge(tx, archive).map(drop)).await;
    assert_eq!(count(&c, farewells).await, 2);
}

#[tokio::test]
async fn emptying_a_room_leaves_who_is_in_other_stories() {
    let (_home, a) = device();
    init(&a.db).await;
    write(&a, |tx| {
        phone(tx)?;
        let met = meet_yuna(tx)?;
        let (yuna, minji) = (room(tx, "y")?, room(tx, "n")?);
        let hook = memory_core::MemoryMutationHook;
        let edit = story_core::EventMutation::EditBody("안녕!".into());
        story_core::mutate_event(tx, &hook, "daily-a", 2, edit)?;
        story_core::clear_rooms(tx, &hook, "daily-a", &[yuna, minji.clone()])?;
        assert_eq!(cast(tx, &met)?, ["A", "Yuna"]);
        // What was said there is still in the branch.
        let kept = story_core::timeline(tx, &met, Some(&minji), &[], 9)?.events;
        assert_eq!(kept[0].body, "안녕");
        Ok(())
    })
    .await;
}

/// Both wrote to Yuna on the same phone before they met again. First messages are allowed there.
async fn one_phone_on_two_devices() -> ([(TempDir, Context); 2], TempDir, FolderTarget) {
    let ([(h1, a), (h2, b)], remote, target) = pair().await;
    write(&a, |tx| {
        phone(tx)?;
        let (mut policy, _) = story_core::schedule::policy(tx, "daily-a")?;
        policy.enabled = true;
        story_core::schedule::set_policy(tx, "daily-a", &policy).map(drop)
    })
    .await;
    both(&a, &b, &target, 1).await;
    for (ctx, body) in [(&a, "PC에서"), (&b, "폰에서")] {
        write(ctx, move |tx| {
            let channel = room(tx, "y")?;
            let said = words("daily-a", "a", &channel, &["a", "y"], body);
            story_core::append_event(tx, said).map(drop)
        })
        .await;
    }
    ([(h1, a), (h2, b)], remote, target)
}
/// Every story of the phone that is not deleted: whether it is the phone, whether people may write
/// first in it, and what was said last.
async fn left_of_the_phone(ctx: &Context) -> Vec<(bool, bool, String)> {
    let found = ctx.db.execute_read(|tx| {
        let mut stories = tx.prepare(
            "SELECT s.id,json_type(meta_json,'$.daily') IS NOT NULL,p.enabled FROM story s
             JOIN proactive_policies p ON p.story_id=s.id WHERE deleted_at IS NULL AND purged=0 ORDER BY s.id",
        )?;
        let rows = stories.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let mut found = vec![];
        for row in rows {
            let (id, is_phone, asked): (String, _, _) = row?;
            let said = story_core::timeline(tx, &id, None, &[], 9)?.events;
            found.push((is_phone, asked, said.into_iter().last().unwrap().body));
        }
        Ok(found)
    });
    found.await.unwrap()
}
fn branch_of_the_phone(tx: &Transaction) -> Result<String> {
    let sql = "SELECT id FROM story WHERE id GLOB 'syncfork-*'";
    Ok(tx.query_row(sql, [], |r| r.get(0))?)
}
/// What "다른 기기 것만 유지" and "이 기기 것만 유지" come down to.
fn keep(tx: &Transaction, the_branch: bool) -> Result<()> {
    let branch = branch_of_the_phone(tx)?;
    if the_branch {
        story_core::move_phone(tx, "daily-a", &branch)?;
    }
    let gone = if the_branch { "daily-a" } else { &branch };
    story_core::soft_delete(tx, "story", gone).map(drop)
}

/// Only one of the two can be the phone, and the other must not vanish, nor have people write first
/// where nobody looks.
#[tokio::test]
async fn a_phone_used_on_two_devices_leaves_a_story_that_can_be_seen() {
    let ([(_h1, a), (_h2, b)], _remote, target) = one_phone_on_two_devices().await;
    both(&a, &b, &target, 3).await;
    for ctx in [&a, &b] {
        let expected = [(true, true, "PC에서"), (false, false, "폰에서")];
        let expected = expected.map(|(phone, asked, last)| (phone, asked, last.to_owned()));
        assert_eq!(left_of_the_phone(ctx).await, expected);
        let others = "SELECT count(*) FROM sync_merge_records WHERE kind<>'auto_fork'";
        assert_eq!(count(ctx, others).await, 0, "it is no conflict of its own");
    }
    let quiet = sync(&a, &target, "full", false).await.unwrap();
    assert!(quiet["pushedBundleSha256"].is_null(), "{quiet}");
}

/// B settles it before A has even met the two. What A then makes by itself is later, and must not undo
/// what a person chose. Emptying the trash in between changes nothing.
#[tokio::test]
async fn what_was_chosen_stays_whoever_hears_of_it_last() {
    for (the_branch, emptied) in [(false, false), (true, false), (true, true)] {
        let ([(_h1, a), (_h2, b)], _remote, target) = one_phone_on_two_devices().await;
        both(&a, &b, &target, 1).await;
        write(&b, move |tx| {
            keep(tx, the_branch)?;
            if emptied {
                let key = story_core::TrashKey {
                    entity_kind: "story".into(),
                    id: "daily-a".into(),
                };
                story_core::purge_trash_item(tx, &memory_core::MemoryMutationHook, &key)?;
            }
            Ok(())
        })
        .await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        both(&a, &b, &target, 3).await;
        for ctx in [&a, &b] {
            let words = if the_branch { "폰에서" } else { "PC에서" };
            assert_eq!(
                left_of_the_phone(ctx).await,
                [(true, true, words.to_owned())]
            );
            let asked =
                "SELECT count(*) FROM sync_merge_records WHERE resolved=0 AND kind='auto_fork'";
            assert_eq!(count(ctx, asked).await, 0, "nobody is asked again");
        }
        let quiet = sync(&a, &target, "full", false).await.unwrap();
        assert!(quiet["pushedBundleSha256"].is_null(), "{quiet}");
    }
}

/// On A the branch got a name after B had made it the phone. The later change wins, as always, and
/// still the phone is not lost.
#[tokio::test]
async fn a_later_change_to_the_branch_takes_no_phone_away() {
    let ([(_h1, a), (_h2, b)], _remote, target) = one_phone_on_two_devices().await;
    both(&a, &b, &target, 3).await;
    write(&b, |tx| keep(tx, true)).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    write(&a, |tx| {
        let sql = "UPDATE story SET title='그날의 문자' WHERE id=?";
        Ok(tx.execute(sql, [branch_of_the_phone(tx)?]).map(drop)?)
    })
    .await;
    both(&a, &b, &target, 3).await;
    for ctx in [&a, &b] {
        assert_eq!(
            left_of_the_phone(ctx).await,
            [(true, true, "폰에서".to_owned())]
        );
        let named = "SELECT count(*) FROM story WHERE title='그날의 문자' AND deleted_at IS NULL";
        assert_eq!(count(ctx, named).await, 1);
    }
}

/// How `outreach.rs` notes who was given a week. The stamp has to be that of the text in the table.
#[tokio::test]
async fn what_sql_itself_puts_together_can_be_sent() {
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    write(&a, |tx| {
        let note =
            "UPDATE story SET meta_json=json_set(meta_json,'$.routinesAsked',json('[\"y\"]'))";
        Ok(tx.execute(note, []).map(drop)?)
    })
    .await;
    both(&a, &b, &target, 1).await;
    let noted = "SELECT count(*) FROM story WHERE meta_json='{\"routinesAsked\":[\"y\"]}'";
    assert_eq!(count(&b, noted).await, 1);
}
