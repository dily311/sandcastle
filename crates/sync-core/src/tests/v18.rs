use super::*;
use memory_core::MemoryMutationHook;
use serde_json::{json, Value};
use story_core::rusqlite::params;
use tempfile::tempdir;

fn open_at(dir: &std::path::Path, version: usize) -> StoryDbActor {
    StoryDbActor::open_file(
        dir.join("story.db"),
        crate::migrations().into_iter().take(version).collect(),
    )
    .unwrap()
}
fn blob(name: &str) -> String {
    crate::sha(name.as_bytes())
}
fn grant_of(tx: &StoryTransaction, sha: &str) -> Vec<(String, Option<String>, Option<String>)> {
    tx.prepare("SELECT visibility_scope,story_id,channel FROM blob_visibility WHERE sha256=? ORDER BY scope_key")
        .unwrap()
        .query_map([sha], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}
fn provenance(tx: &StoryTransaction, kind: &str, id: &str) -> (String, i64, String) {
    tx.query_row(
        "SELECT provenance_device_id,updated_at,payload_sha256 FROM sync_entity_provenance WHERE entity_kind=? AND entity_id=?",
        [kind, id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .unwrap()
}

#[tokio::test]
async fn upgrade_to_18_cleans_reserved_fields_and_keeps_every_hash_valid() {
    let dir = tempdir().unwrap();
    let (b1, b2, b3, b4, b5) = (
        blob("scene"),
        blob("dm"),
        blob("lost"),
        blob("sticker"),
        blob("later"),
    );
    let old = open_at(dir.path(), 17);
    let refs = (b1.clone(), b2.clone(), b3.clone(), b4.clone(), b5.clone());
    let clean_before = old
        .execute_write(move |tx| {
            let (b1, b2, b3, b4, b5) = refs;
            let later = json!({"initialClockSnapshot":{"driver":"manual","clockAtMs":9},
                "later":[{"id":"l1","story":"s","channel":"dm:y","to":["y"],"body":"hi","attachments":[b5],"at":5,"reply":true,"ownerDeviceId":"forged"}]});
            tx.execute_batch(
                "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',1,1),('y','character','Y',1,1);",
            )?;
            tx.execute(
                "INSERT INTO story(id,title,persona_id,clock_at,meta_json,created_at,updated_at) VALUES('s','S','a',0,?,1,1)",
                [later.to_string()],
            )?;
            tx.execute(
                "INSERT INTO story(id,title,persona_id,clock_at,meta_json,created_at,updated_at) VALUES('c','Clean','a',0,?,1,1)",
                [json!({"assets":{"backgroundBlobSha256":b1}}).to_string()],
            )?;
            tx.execute(
                "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json) VALUES('s',1,'u1',0,0,'scene','user',?,?)",
                [format!("look {b1}"), json!({"literalDraft":true,"keep":1}).to_string()],
            )?;
            tx.execute(
                "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('s',2,'u2',0,0,'dm:y','assistant',?)",
                [format!("secret {b2}")],
            )?;
            tx.execute_batch(
                "INSERT INTO event_audience VALUES('s',1,'a'),('s',2,'a'),('s',2,'y');
                 INSERT INTO threads(id,story_id,channel,created_at) VALUES('n','s','notice:guild',1);
                 INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
                 VALUES('dm-note','s','turn','k','b',2,1,1,1),('scene-note','s','turn','k','b',1,2,1,1);
                 INSERT INTO short_term_note_witnesses VALUES('dm-note','y'),('dm-note','a');
                 INSERT INTO sync_target_state(target_key,key_generation_id,active_meta_version_tag,kdf_salt_b64,key_fingerprint,
                   last_pushed_logical_digest,last_pushed_bundle_version_tag,updated_at)
                 VALUES('t','k','v','salt','0123456789abcdef',
                   '0000000000000000000000000000000000000000000000000000000000000000','tag',1);",
            )?;
            tx.execute(
                "INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at) VALUES('g','sticker_pack','G','g',?,'{}',1,1)",
                [json!({"img":b4}).to_string()],
            )?;
            for b in [&b1, &b2, &b3, &b4, &b5] {
                tx.execute("INSERT INTO sync_blobs VALUES(?,'image/png',1,1)", [b])?;
            }
            current_event_hash(tx, "s", 1)?;
            current_event_hash(tx, "s", 2)?;
            Ok(provenance(tx, "story", "c"))
        })
        .await
        .unwrap();
    assert!(old.drain_and_close(std::time::Duration::from_secs(5)).await);
    let db = test_db(dir.path());
    db.execute_read(move |tx| {
        assert_eq!(current_visibility_epoch(tx)?, 1);
        let meta: String = tx.query_row("SELECT meta_json FROM event WHERE seq=1", [], |r| r.get(0))?;
        assert_eq!(serde_json::from_str::<Value>(&meta).unwrap(), json!({"keep":1}));
        let chain: Vec<(i64, Option<String>)> = tx
            .prepare("SELECT rev,parent_hash FROM event_version_ancestry WHERE story_id='s' AND seq=1 ORDER BY rev")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        assert_eq!(chain.len(), 2);
        assert!(chain[0].1.is_none() && chain[1].1.is_some());
        let story: Value = serde_json::from_str(&story(tx, "s")?.meta_json).unwrap();
        assert!(story.get("initialClockSnapshot").is_none());
        assert_eq!(story["later"][0]["legacyQuarantined"], true);
        assert!(story["later"][0].get("ownerDeviceId").is_none());
        assert_eq!(provenance(tx, "story", "c"), clean_before);
        assert!(!tx.prepare("SELECT 1 FROM threads WHERE channel GLOB 'notice:*'")?.exists([])?);
        let room: (String, String) = tx.query_row(
            "SELECT channel,audience_key FROM short_term_notes WHERE id='dm-note'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(room, ("dm:y".into(), r#"["a","y"]"#.into()));
        let scene: String = tx.query_row("SELECT audience_key FROM short_term_notes WHERE id='scene-note'", [], |r| r.get(0))?;
        assert_eq!(scene, "");
        assert_eq!(grant_of(tx, &b1)[0].0, "story_public");
        assert_eq!(grant_of(tx, &b2), [("audience".into(), Some("s".into()), Some("dm:y".into()))]);
        assert_eq!(grant_of(tx, &b3), [("legacy_restricted".into(), None, None)]);
        assert_eq!(grant_of(tx, &b4), [("global".into(), None, None)]);
        assert_eq!(grant_of(tx, &b5), [("audience".into(), Some("s".into()), Some("dm:y".into()))]);
        let digest: Option<String> =
            tx.query_row("SELECT last_pushed_logical_digest FROM sync_target_state", [], |r| r.get(0))?;
        assert!(digest.is_none());
        // Every stored hash still matches what it covers.
        crate::merge::snapshot(tx)?;
        Ok(())
    })
    .await
    .unwrap();
}

async fn purge(db: &StoryDbActor, kind: &str, id: &str) {
    let (kind, id) = (kind.to_owned(), id.to_owned());
    db.execute_write(move |tx| {
        if kind == "story" {
            soft_delete(tx, "story", &id)?;
        } else {
            tx.execute("UPDATE library_items SET deleted_at=1 WHERE id=?", [&id])?;
        }
        purge_trash_item(
            tx,
            &MemoryMutationHook,
            &TrashKey {
                entity_kind: kind,
                id,
            },
        )
    })
    .await
    .unwrap();
}
fn item(tx: &StoryTransaction, id: &str) -> (String, String, String, bool) {
    tx.query_row(
        "SELECT name,data_json,raw_json,purged FROM library_items WHERE id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .unwrap()
}
fn add_item(tx: &StoryTransaction, id: &str, kind: &str, story: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO library_items(id,kind,name,scope,scope_id,order_key,data_json,raw_json,created_at,updated_at)
         VALUES(?1,?2,'Item','story',?3,?1,'{\"code\":\"secret\"}','{\"raw\":\"secret\"}',1,1)",
        [id, kind, story],
    )?;
    Ok(())
}

#[tokio::test]
async fn purged_items_stay_tombstones_that_trash_and_expiry_never_bring_back() {
    let dir = tempdir().unwrap();
    let a = test_db(dir.path());
    init(&a).await;
    a.execute_write(|tx| {
        add_item(tx, "book", "lorebook", "s")?;
        add_item(tx, "script", "story_script", "s")?;
        tx.execute_batch(
            "INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at)
             VALUES('global','preset','P','p','{}','{\"raw\":1}',1,1);
             INSERT INTO story_lorebooks VALUES('s','book',0);
             INSERT INTO user_script_approvals VALUES('s','script','0000000000000000000000000000000000000000000000000000000000000000',1);",
        )?;
        assert_eq!(library_soft_delete(tx, "script").unwrap_err().code(), "VALIDATION_ERROR");
        Ok(())
    })
    .await
    .unwrap();
    purge(&a, "library_item", "global").await;
    let epoch = a.execute_read(current_visibility_epoch).await.unwrap();
    purge(&a, "story", "s").await;
    a.execute_write(move |tx| {
        for id in ["global", "book", "script"] {
            assert_eq!(
                item(tx, id),
                ("[Purged]".into(), "{}".into(), "{}".into(), true)
            );
            assert_eq!(
                restore_trash(tx, "library_item", id).unwrap_err().code(),
                "TRASH_ITEM_NOT_FOUND"
            );
        }
        assert!(!tx.prepare("SELECT 1 FROM story_lorebooks")?.exists([])?);
        assert!(!tx
            .prepare("SELECT 1 FROM user_script_approvals")?
            .exists([])?);
        assert!(current_visibility_epoch(tx)? > epoch);
        assert!(list_trash(tx, 30, i64::MAX)?
            .iter()
            .all(|t| t.entity_kind != "library_item"));
        Ok(())
    })
    .await
    .unwrap();
    purge_trash(
        &a,
        std::sync::Arc::new(MemoryMutationHook),
        PurgeScope::All,
        Default::default(),
    )
    .await
    .unwrap();
    a.execute_read(|tx| {
        assert_eq!(
            tx.query_row("SELECT count(*) FROM library_items", [], |r| r
                .get::<_, i64>(0))?,
            3
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_purge_outranks_any_later_edit_in_both_directions() {
    let (da, dbb) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(dbb.path()));
    init(&a).await;
    a.execute_write(|tx| add_item(tx, "book", "lorebook", "s"))
        .await
        .unwrap();
    import(&b, export(&a).await).await;
    purge(&a, "story", "s").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    b.execute_write(|tx| {
        tx.execute(
            "UPDATE story SET title='Newer on B',updated_at=?1 WHERE id='s'",
            [now_ms()],
        )?;
        tx.execute(
            "UPDATE library_items SET name='Newer on B',updated_at=?1 WHERE id='book'",
            [now_ms()],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    import(&a, export(&b).await).await;
    import(&b, export(&a).await).await;
    for db in [&a, &b] {
        db.execute_read(|tx| {
            let (purged, title): (bool, String) =
                tx.query_row("SELECT purged,title FROM story WHERE id='s'", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            assert!(purged);
            assert_eq!(title, "[Purged]");
            assert_eq!(
                item(tx, "book"),
                ("[Purged]".into(), "{}".into(), "{}".into(), true)
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_purged_story_grows_no_new_branch_but_its_living_child_stays() {
    let (da, dbb) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(dbb.path()));
    init(&a).await;
    import(&b, export(&a).await).await;
    let kid = a
        .execute_write(|tx| {
            let kid = fork_story(tx, "s", Some(1), "kid")?.id;
            append(tx, &kid, "kid-event")?;
            Ok(kid)
        })
        .await
        .unwrap();
    import(&b, export(&a).await).await;
    b.execute_write(|tx| append(tx, "s", "offline"))
        .await
        .unwrap();
    purge(&a, "story", "s").await;
    let stats = import(&a, export(&b).await).await;
    assert_eq!(stats.forks, 0);
    let check = kid.clone();
    a.execute_read(move |tx| {
        assert!(!tx
            .prepare("SELECT 1 FROM story WHERE id GLOB 'syncfork-*'")?
            .exists([])?);
        assert!(!tx
            .prepare("SELECT 1 FROM event WHERE uid='offline'")?
            .exists([])?);
        assert_eq!(winner(tx, &check, 2)?.body, "kid-event");
        assert_eq!(winner(tx, &check, 1)?.body, "common");
        Ok(())
    })
    .await
    .unwrap();
    import(&b, export(&a).await).await;
    b.execute_read(move |tx| {
        assert!(tx
            .prepare("SELECT 1 FROM story WHERE id='s' AND purged=1")?
            .exists([])?);
        assert!(!tx
            .prepare("SELECT 1 FROM story WHERE id GLOB 'syncfork-*'")?
            .exists([])?);
        assert!(!story(tx, &kid)?.purged);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_third_device_reuses_the_branch_copy_it_already_has() {
    let (da, dbb, dc) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let (a, b, c) = (test_db(da.path()), test_db(dbb.path()), test_db(dc.path()));
    init(&a).await;
    let picture = blob("cover");
    let shared = picture.clone();
    a.execute_write(move |tx| {
        add_item(tx, "book", "story_script", "s")?;
        tx.execute_batch("INSERT INTO story_lorebooks VALUES('s','book',0);")?;
        let meta = json!({"assets":{"backgroundBlobSha256":shared}}).to_string();
        tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [meta])?;
        grant_blob(tx, &shared, "story_public", Some("s"), None, &[])?;
        Ok(())
    })
    .await
    .unwrap();
    for peer in [&b, &c] {
        import(peer, export(&a).await).await;
    }
    a.execute_write(|tx| {
        append(tx, "s", "winner")?;
        tx.execute("UPDATE event SET real_at_ms=1 WHERE uid='winner'", [])?;
        finalize_initial_event_hash(tx, "s", 2)
    })
    .await
    .unwrap();
    b.execute_write(|tx| append(tx, "s", "loser"))
        .await
        .unwrap();
    import(&c, export(&b).await).await;
    let stats = import(&a, export(&b).await).await;
    assert_eq!(stats.forks, 1);
    let (f, copy) = a
        .execute_write(|tx| {
            let f: String =
                tx.query_row("SELECT id FROM story WHERE id GLOB 'syncfork-*'", [], |r| {
                    r.get(0)
                })?;
            let copy: String = tx.query_row(
                "SELECT id FROM library_items WHERE scope_id=? AND kind='story_script'",
                [&f],
                |r| r.get(0),
            )?;
            assert!(copy.starts_with("synccopy-"));
            assert!(tx
                .prepare("SELECT 1 FROM story_lorebooks WHERE story_id=? AND lorebook_id=?")?
                .exists([&f, &copy])?);
            assert!(!tx
                .prepare("SELECT 1 FROM user_script_approvals WHERE story_id=?")?
                .exists([&f])?);
            tx.execute(
                "UPDATE library_items SET name='Edited after the split',updated_at=99 WHERE id=?",
                [&copy],
            )?;
            Ok((f, copy))
        })
        .await
        .unwrap();
    let a_stamp = {
        let copy = copy.clone();
        a.execute_read(move |tx| Ok(provenance(tx, "library_item", &copy)))
            .await
            .unwrap()
    };
    // C still holds the loser in the story itself and splits on its own, after it took the copy.
    import(&c, export(&a).await).await;
    let (f2, copy2, picture2) = (f.clone(), copy.clone(), picture.clone());
    c.execute_read(move |tx| {
        assert!(story(tx, &f2).is_ok());
        assert_eq!(item(tx, &copy2).0, "Edited after the split");
        assert_eq!(provenance(tx, "library_item", &copy2), a_stamp);
        assert!(grant_of(tx, &picture2)
            .iter()
            .any(|g| g.1.as_deref() == Some(f2.as_str())));
        Ok(())
    })
    .await
    .unwrap();
    for _ in 0..2 {
        for (from, to) in [(&a, &c), (&c, &a), (&b, &a), (&a, &b), (&b, &c), (&c, &b)] {
            import(to, export(from).await).await;
        }
    }
    let rows = |db: StoryDbActor| async move {
        db.execute_read(|tx| {
            Ok(tx
                .prepare("SELECT id,name,scope_id,purged FROM library_items ORDER BY id")?
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, bool>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .unwrap()
    };
    let all = rows(a.clone()).await;
    assert_eq!(all, rows(b.clone()).await);
    assert_eq!(all, rows(c.clone()).await);
}

fn checkpoint(
    tx: &StoryTransaction,
    story: &str,
    uid: &str,
    at: i64,
    prev: i64,
) -> Result<EventRecord> {
    let snapshot = json!({"driver":"manual","clockAtMs":at,"anchorRealAtMs":null,"paused":false,"capHours":null,
        "prevClockSnapshot":{"driver":"manual","clockAtMs":prev,"anchorRealAtMs":null,"paused":false,"capHours":null}});
    let e = append_event(
        tx,
        AppendEventInput {
            story_id: story.into(),
            uid: Some(uid.into()),
            actor_id: Some("a".into()),
            channel: "notice:variables".into(),
            kind: "clock".into(),
            body: String::new(),
            audience_ids: vec!["a".into()],
            at_ms: None,
            meta_json: Some(
                json!({"varScope":"story_public","clockSnapshot":snapshot}).to_string(),
            ),
            place: None,
        },
    )?;
    tx.execute("UPDATE story SET clock_at=? WHERE id=?", params![at, story])?;
    Ok(e)
}
fn clock(tx: &StoryTransaction, id: &str) -> i64 {
    tx.query_row("SELECT clock_at FROM story WHERE id=?", [id], |r| r.get(0))
        .unwrap()
}

#[tokio::test]
async fn a_split_clock_comes_from_its_own_line_and_travels_to_other_devices() {
    let (da, dbb, dc, dd) = (
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
        tempdir().unwrap(),
    );
    let (a, b, c) = (test_db(da.path()), test_db(dbb.path()), test_db(dc.path()));
    init(&a).await;
    a.execute_write(|tx| {
        tx.execute("UPDATE story SET clock_at=1000 WHERE id='s'", [])?;
        // An older branch with a clock of its own. It is no part of what follows.
        let sibling = fork_story(tx, "s", Some(1), "sibling")?.id;
        checkpoint(tx, &sibling, "sibling-clock", 7777, 777)?;
        Ok(())
    })
    .await
    .unwrap();
    import(&b, export(&a).await).await;
    import(&c, export(&a).await).await;
    a.execute_write(|tx| checkpoint(tx, "s", "jump", 4000, 1000).map(drop))
        .await
        .unwrap();
    b.execute_write(|tx| {
        append(tx, "s", "message")?;
        tx.execute("UPDATE event SET real_at_ms=1 WHERE uid='message'", [])?;
        finalize_initial_event_hash(tx, "s", 2)
    })
    .await
    .unwrap();
    let stats = import(&a, export(&b).await).await;
    assert_eq!(stats.forks, 1);
    let f = a
        .execute_read(|tx| {
            let f: String =
                tx.query_row("SELECT id FROM story WHERE id GLOB 'syncfork-*'", [], |r| {
                    r.get(0)
                })?;
            assert_eq!(clock(tx, "s"), 1000);
            assert_eq!(clock(tx, &f), 4000);
            let base: String = tx.query_row(
                "SELECT baseline_clock_json FROM branch_clock_baselines WHERE story_id='s'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(
                serde_json::from_str::<Value>(&base).unwrap()["clockAtMs"],
                1000
            );
            let initial: Value = serde_json::from_str(&story(tx, &f)?.meta_json).unwrap();
            assert_eq!(initial["initialClockSnapshot"]["clockAtMs"], 1000);
            let s_meta: Value = serde_json::from_str(&story(tx, "s")?.meta_json).unwrap();
            assert!(s_meta.get("initialClockSnapshot").is_none());
            assert_eq!(provenance(tx, "story", &f).0, "merge");
            Ok(f)
        })
        .await
        .unwrap();
    // A device that only hears of it later ends up the same.
    import(&c, export(&a).await).await;
    import(&b, export(&a).await).await;
    for db in [&b, &c] {
        let f = f.clone();
        db.execute_read(move |tx| {
            assert_eq!(clock(tx, "s"), 1000);
            assert_eq!(clock(tx, &f), 4000);
            let (_, _, hash) = provenance(tx, "story", "s");
            assert!(tx
                .prepare("SELECT 1 FROM branch_clock_baselines WHERE story_id='s'")?
                .exists([])?);
            assert_eq!(hash.len(), 64);
            Ok(())
        })
        .await
        .unwrap();
    }
    // A full restore keeps it as well.
    let home = da.path().to_owned();
    let snap = a
        .execute_read(move |tx| crate::backup::snapshot(tx, &home, &Default::default()))
        .await
        .unwrap();
    let file = dd.path().join("all.scbackup");
    crate::backup::export(snap, da.path(), &file, None).unwrap();
    let archive = crate::backup::read(dc.path(), &file, None).unwrap();
    c.execute_control_write(move |tx| crate::backup::replace(tx, archive))
        .await
        .unwrap();
    c.execute_read(|tx| {
        let found = reconstruct_branch_clock(tx, "s", tip_seq(tx, "s")?, None)?;
        assert_eq!(
            found.map(|f| (f.0.clock_at_ms, f.1)),
            Some((1000, ClockSource::Baseline))
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_branch_from_the_past_starts_at_the_clock_of_that_point() {
    let dir = tempdir().unwrap();
    let a = test_db(dir.path());
    init(&a).await;
    a.execute_write(|tx| {
        append(tx, "s", "second")?;
        checkpoint(tx, "s", "jump", 4000, 1000)?;
        let past = fork_story(tx, "s", Some(2), "past")?;
        assert_eq!(past.clock.stored_clock_at_ms, 1000);
        let meta: Value = serde_json::from_str(&past.meta_json).unwrap();
        assert_eq!(meta["initialClockSnapshot"]["clockAtMs"], 1000);
        let tip = fork_story(tx, "s", None, "tip")?;
        assert_eq!(
            (tip.fork_seq, tip.clock.stored_clock_at_ms),
            (Some(3), 4000)
        );
        Ok(())
    })
    .await
    .unwrap();
}

fn room_event(
    tx: &StoryTransaction,
    seq: i64,
    channel: &str,
    kind: &str,
    actor: &str,
    body: &str,
    audience: &[&str],
) -> Result<()> {
    tx.execute(
        "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,actor_id,body) VALUES('s',?1,?2,0,0,?3,?4,?5,?6)",
        params![seq, format!("e{seq}"), channel, kind, actor, body],
    )?;
    for person in audience {
        tx.execute(
            "INSERT INTO event_audience VALUES('s',?,?)",
            params![seq, person],
        )?;
    }
    finalize_initial_event_hash(tx, "s", seq)?;
    if kind == "assistant" {
        memory_core::apply_event_notes(tx, &winner(tx, "s", seq)?)?;
    }
    Ok(())
}

#[tokio::test]
async fn notes_of_two_rooms_with_the_same_people_stay_apart_and_are_not_told_on() {
    let dir = tempdir().unwrap();
    let db = test_db(dir.path());
    db.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',1,1),('y','character','Y',1,1),('z','character','Z',1,1);
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','a',0,1,1);",
        )?;
        room_event(tx, 1, "dm:y", "assistant", "y", r#"<note key="plan">dm plan</note>"#, &["a", "y"])?;
        room_event(tx, 2, "letter:y", "assistant", "y", r#"<note key="plan">letter plan</note>"#, &["a", "y"])?;
        let notes: Vec<(String, String, String)> = tx
            .prepare("SELECT channel,note_key,body FROM short_term_notes ORDER BY channel")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        assert_eq!(
            notes,
            [
                ("dm:y".into(), "plan".into(), "dm plan".into()),
                ("letter:y".into(), "plan".into(), "letter plan".into())
            ]
        );
        let winners = memory_core::winners_including_deleted(tx, "s", Some("short_term_note"))?;
        assert_eq!(winners.len(), 2);
        assert!(winners.iter().all(|w| w.status == "active"));
        let pair = ["a".to_owned(), "y".to_owned()];
        let seen = memory_core::list_authorized_memories(tx, "s", &pair, false, false, &pair, false)?;
        assert_eq!(seen.short_term_notes.len(), 2);
        // Z hears in the scene what happened before. That never opens a room.
        room_event(tx, 3, "scene", "caught_up", "z", "", &["a", "y", "z"])?;
        let all = ["a".to_owned(), "y".to_owned(), "z".to_owned()];
        let told = memory_core::list_authorized_memories(tx, "s", &all, false, false, &all, false)?;
        assert!(told.short_term_notes.is_empty());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn winner_checkpoint_split_restores_losing_fork_baseline_and_body_end_byte_journal() {
    // Valid monotonic bodyEndByte continuationJournal passes; non-monotonic fails.
    assert!(validate_reserved_event_meta(
        "scene",
        "assistant",
        &json!({
            "continuationJournal": [
                { "bodyEndByte": 120, "scriptEffects": [] },
                { "bodyEndByte": 240, "scriptEffects": [{ "ops": [] }] }
            ]
        })
        .to_string(),
    )
    .is_ok());
    assert!(validate_reserved_event_meta(
        "scene",
        "assistant",
        &json!({
            "continuationJournal": [
                { "bodyEndByte": 240, "scriptEffects": [] },
                { "bodyEndByte": 120, "scriptEffects": [] }
            ]
        })
        .to_string(),
    )
    .is_err());

    // Symmetric split: target wins tie-break with the clockSnapshot checkpoint (real_at_ms=10),
    // while losing fork f has only a regular message (real_at_ms=20) and no checkpoint.
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let db_a = test_db(a.path());
    let db_b = test_db(b.path());
    for db in [&db_a, &db_b] {
        db.execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('p','persona','P',1,1);
                 INSERT INTO story(id,title,persona_id,clock_driver,clock_at,created_at,updated_at)
                 VALUES('s','S','p','manual',1000,1,1);
                 INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body)
                 VALUES('s',1,'e1',1000,1,'scene','user','start');",
            )?;
            finalize_initial_event_hash(tx, "s", 1)?;
            Ok(())
        })
        .await
        .unwrap();
    }
    // Peer A advances clock 1000 -> 4000 at seq=2 with earlier real_at_ms=10 (so A stays on target 's').
    let ck = json!({
        "varScope": "story_public",
        "clockSnapshot": {
            "driver": "manual",
            "clockAtMs": 4000,
            "anchorRealAtMs": null,
            "paused": false,
            "capHours": null,
            "prevClockSnapshot": {
                "driver": "manual",
                "clockAtMs": 1000,
                "anchorRealAtMs": null,
                "paused": false,
                "capHours": null
            }
        }
    });
    db_a.execute_write(move |tx| {
        tx.execute(
            "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json)
             VALUES('s',2,'ck-win',4000,10,'notice:variables','clock','',?)",
            [ck.to_string()],
        )?;
        tx.execute(
            "UPDATE story SET clock_at=4000,updated_at=20 WHERE id='s'",
            [],
        )?;
        finalize_initial_event_hash(tx, "s", 2)?;
        Ok(())
    })
    .await
    .unwrap();
    // Peer B writes a regular message at seq=2 with later real_at_ms=20 (so B moves to fork f).
    db_b.execute_write(|tx| {
        tx.execute(
            "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body)
             VALUES('s',2,'msg-lose',1000,20,'scene','user','still day 1')",
            [],
        )?;
        finalize_initial_event_hash(tx, "s", 2)?;
        Ok(())
    })
    .await
    .unwrap();

    // Sync B -> A (target keeps checkpoint at 4000; newly created fork f must restore baseline 1000, NOT 4000!)
    let snap_b = db_b.execute_read(merge::snapshot).await.unwrap();
    db_a.execute_write(move |tx| {
        let mut q = merge::Quota::default();
        merge::apply(tx, &snap_b, "dev-b", "run-sym", &mut q)?;
        assert_eq!(story(tx, "s")?.clock.stored_clock_at_ms, 4000);
        let fork_id: String =
            tx.query_row("SELECT id FROM story WHERE id GLOB 'syncfork-*'", [], |r| {
                r.get(0)
            })?;
        let fork_story_rec = story(tx, &fork_id)?;
        assert_eq!(fork_story_rec.clock.stored_clock_at_ms, 1000);
        let fork_meta: Value = serde_json::from_str(&fork_story_rec.meta_json).unwrap();
        assert_eq!(fork_meta["initialClockSnapshot"]["clockAtMs"], 1000);
        let baseline: String = tx.query_row(
            "SELECT baseline_clock_json FROM branch_clock_baselines WHERE story_id='s'",
            [],
            |r| r.get(0),
        )?;
        let baseline_v: Value = serde_json::from_str(&baseline).unwrap();
        assert_eq!(baseline_v["clockAtMs"], 1000);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn v3_design_schema_18_upgrades_to_19_keeping_global_user_script_separate_from_story_script()
{
    let dir = tempdir().unwrap();
    let old = open_at(dir.path(), 18);
    old.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',1,1);
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','a',0,1,1);",
        )?;
        library_upsert(
            tx,
            LibraryInput {
                id: Some("manual-1".into()),
                kind: "user_script".into(),
                name: "Manual".into(),
                scope: "global".into(),
                scope_id: None,
                enabled: true,
                sort_order: 0,
                data_json: r#"{"code":"/echo hi","about":"manual"}"#.into(),
                raw_json: None,
            },
        )?;
        Ok(())
    })
    .await
    .unwrap();
    assert!(old.drain_and_close(std::time::Duration::from_secs(5)).await);

    let db = open_at(dir.path(), 19);
    db.execute_write(|tx| {
        let ver: i64 = tx.query_row(
            "SELECT schema_version FROM story_meta WHERE id=1",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(ver, 19);
        // Existing global v3-design manual user_script remains visible in library_list.
        let listed = library_list(tx, Some("user_script"), false)?;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "manual-1");
        // Story-scoped automated story_script is rejected by generic library_upsert and hidden from library_list.
        assert!(library_upsert(
            tx,
            LibraryInput {
                id: None,
                kind: STORY_SCRIPT.into(),
                name: "Auto".into(),
                scope: "story".into(),
                scope_id: Some("s".into()),
                enabled: true,
                sort_order: 0,
                data_json: "{}".into(),
                raw_json: None,
            },
        )
        .is_err());
        Ok(())
    })
    .await
    .unwrap();
}
