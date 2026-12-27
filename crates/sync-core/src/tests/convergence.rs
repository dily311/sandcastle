use super::*;
use memory_core::MemoryMutationHook;
use tempfile::tempdir;

async fn edit(db: &StoryDbActor, id: &str, k: i64, op: EventMutation) -> String {
    let id = id.to_owned();
    db.execute_write(move |tx| {
        mutate_event(tx, &MemoryMutationHook, &id, k, op)?;
        current_event_hash(tx, &id, k)
    })
    .await
    .unwrap()
}
async fn child(db: &StoryDbActor, parent: &str, k: i64) -> String {
    let p = parent.to_owned();
    db.execute_write(move |tx| Ok(fork_story(tx, &p, Some(k), "child")?.id))
        .await
        .unwrap()
}
async fn event(db: &StoryDbActor, id: &str, k: i64) -> EventRecord {
    let id = id.to_owned();
    db.execute_read(move |tx| winner(tx, &id, k)).await.unwrap()
}
async fn extend(db: &StoryDbActor, id: &str, uid: &str) {
    let (id, uid) = (id.to_owned(), uid.to_owned());
    db.execute_write(move |tx| append(tx, &id, &uid))
        .await
        .unwrap();
}
async fn rounds(a: &StoryDbActor, b: &StoryDbActor) {
    for _ in 0..2 {
        for (source, dest) in [(a, b), (b, a)] {
            let stats = import(dest, export(source).await).await;
            assert_eq!((stats.forks, stats.events), (0, 0));
        }
    }
}
#[tokio::test]
async fn edit_conflict_on_inherited_prefix_materializes_both_suffixes() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    for name in ["two", "three"] {
        extend(&a, "s", name).await;
    }
    let c = child(&a, "s", 3).await;
    import(&b, export(&a).await).await;
    let left = edit(&a, &c, 2, EventMutation::EditBody("left".into())).await;
    let right = edit(&b, &c, 2, EventMutation::EditBody("right".into())).await;
    let (w, l) = if left < right { (&a, &b) } else { (&b, &a) };
    // The losing side owns a snapshot of the advanced parent at 3.
    // The winning side still inherits its original revision.
    edit(l, "s", 3, EventMutation::EditBody("advanced".into())).await;
    extend(l, &c, "losing-four").await;
    extend(w, &c, "winning-four").await;
    let (dw, dl) = (export(w).await, export(l).await);
    let stats = import(w, dl).await;
    let f = stats.routes[&(c.clone(), 2)].clone();
    assert_eq!(stats.forks, 1);
    assert_eq!(import(l, dw).await.forks, 1);
    for store in [w, l] {
        assert_eq!(
            event(store, &c, 3).await.uid,
            det_shadow_uid(&c, 3, "three")
        );
        assert_eq!(event(store, &c, 3).await.body, "three");
        assert_eq!(event(store, &c, 4).await.uid, "winning-four");
        assert_eq!(event(store, &f, 3).await.body, "three");
        assert_eq!(event(store, &f, 4).await.uid, "losing-four");
        assert!(event(store, &f, 2).await.uid.starts_with("syncevt-"));
    }
    rounds(w, l).await;
}
#[tokio::test]
async fn inherited_gap_is_filled_on_both_paths_before_continuation() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    for name in ["two", "three"] {
        extend(&a, "s", name).await;
    }
    let c = child(&a, "s", 3).await;
    import(&b, export(&a).await).await;
    let l = edit(&a, &c, 2, EventMutation::EditBody("left".into())).await;
    let r = edit(&b, &c, 2, EventMutation::EditBody("right".into())).await;
    let (w, loser) = if l < r { (&a, &b) } else { (&b, &a) };
    extend(loser, &c, "four").await;
    let (dw, dl) = (export(w).await, export(loser).await);
    let f = import(w, dl).await.routes[&(c.clone(), 2)].clone();
    import(loser, dw).await;
    for k in 2..=4 {
        let e = event(w, &f, k).await;
        assert_eq!(e.uid, event(loser, &f, k).await.uid);
        if k == 3 {
            assert!(e.uid.starts_with("synccont-"));
            assert_eq!(e.origin_uid.as_deref(), Some("three"));
        }
    }
    rounds(w, loser).await;
}
#[tokio::test]
async fn historical_child_on_shadowed_parent_and_purge_case_zero() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    let p = child(&a, "s", 1).await;
    import(&b, export(&a).await).await;
    let c = child(&a, &p, 1).await;
    edit(&b, &p, 1, EventMutation::EditBody("advanced".into())).await;
    import(&b, export(&a).await).await;
    let old = event(&b, &c, 1).await;
    assert_eq!((old.uid, old.rev), (det_shadow_uid(&c, 1, "common"), 1));
    assert_eq!(event(&b, &p, 1).await.uid, det_shadow_uid(&p, 1, "common"));
    assert_eq!(event(&b, &p, 1).await.body, "advanced");
    let grand = child(&b, &c, 1).await;
    // Independently inherited branch (no physical row on the receiver).
    let fresh = child(&a, "s", 1).await;
    import(&b, export(&a).await).await;
    let leaf = child(&b, &fresh, 1).await;
    edit(&a, &fresh, 1, EventMutation::Purge).await;
    let stats = import(&b, export(&a).await).await;
    assert_eq!(stats.forks, 0);
    let tomb = event(&b, &fresh, 1).await;
    assert!(tomb.purged && tomb.deleted && tomb.audience_ids.is_empty() && tomb.body.is_empty());
    assert_eq!(tomb.uid, det_shadow_uid(&fresh, 1, "common"));
    assert_eq!(
        event(&b, &leaf, 1).await.uid,
        det_shadow_uid(&leaf, 1, "common")
    );
    for id in ["s", &leaf, &grand] {
        assert_eq!(event(&b, id, 1).await.body, "common")
    }
    assert_eq!(import(&b, export(&a).await).await.events, 0);
}
#[tokio::test]
async fn sibling_root_nested_edit_remote_winner_and_purge_stays_on_matching_branch() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    import(&b, export(&a).await).await;
    let ha = edit(&a, "s", 1, EventMutation::EditBody("left".into())).await;
    let hb = edit(&b, "s", 1, EventMutation::EditBody("right".into())).await;
    let (winner, loser) = if ha < hb { (&a, &b) } else { (&b, &a) };
    let f = import(winner, export(loser).await).await.routes[&("s".into(), 1)].clone();
    let alias = event(winner, &f, 1).await.uid;
    assert!(alias.starts_with("syncevt-"));
    let wire = serde_json::to_value(export(winner).await).unwrap();
    assert_eq!(wire["stories"][0]["id"], "s");
    assert_eq!(wire["stories"][1]["conflictSourceStoryId"], "s");
    let base = export(loser).await;
    // Predict which of two edits wins using the common parent. Make the
    // incoming edit that winner, independent of the clock and device IDs.
    let parent = base.hash("s", 1).unwrap();
    let mut prior = event(loser, "s", 1).await;
    let mut hash = |body: &str| {
        prior.body = body.into();
        event_version_hash(&prior, &[], Some(parent)).unwrap()
    };
    let (incoming, local) = if hash("first") < hash("second") {
        ("first", "second")
    } else {
        ("second", "first")
    };
    edit(winner, &f, 1, EventMutation::EditBody(local.into())).await;
    edit(loser, "s", 1, EventMutation::EditBody(incoming.into())).await;
    let stats = import(winner, export(loser).await).await;
    assert_eq!(stats.forks, 1);
    assert_eq!(stats.routes[&("s".into(), 1)], f);
    let nested = event(winner, &f, 1).await;
    assert_eq!((nested.uid, nested.body), (alias, incoming.to_owned()));
    assert_eq!(import(winner, base).await.forks, 0);
    edit(winner, "s", 1, EventMutation::Purge).await;
    assert!(event(winner, &f, 1).await.purged);
    extend(loser, "s", "after-purge").await;
    let stats = import(winner, export(loser).await).await;
    assert_eq!(stats.routes[&("s".into(), 2)], "s");
    assert_eq!(event(winner, "s", 2).await.uid, "after-purge");
}
#[tokio::test]
async fn discarded_live_loser_routes_continuation_to_purged_fork() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    import(&b, export(&a).await).await;
    extend(&a, "s", "alpha").await;
    extend(&b, "s", "beta").await;
    let (w, l) = if a
        .execute_read(|tx| {
            Ok((
                winner(tx, "s", 2)?.real_at_ms,
                tx.query_row("SELECT device_id FROM sync_device_config", [], |r| {
                    r.get::<_, String>(0)
                })?,
            ))
        })
        .await
        .unwrap()
        < b.execute_read(|tx| {
            Ok((
                winner(tx, "s", 2)?.real_at_ms,
                tx.query_row("SELECT device_id FROM sync_device_config", [], |r| {
                    r.get::<_, String>(0)
                })?,
            ))
        })
        .await
        .unwrap()
    {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let f = import(w, export(l).await).await.routes[&("s".into(), 2)].clone();
    assert_ne!(f, "s");
    edit(w, &f, 2, EventMutation::Purge).await;
    extend(l, "s", "continued").await;
    let stats = import(w, export(l).await).await;
    assert_eq!(stats.routes[&("s".into(), 3)], f);
    assert!(event(w, &f, 2).await.purged);
    assert_eq!(event(w, &f, 3).await.uid, "continued");
}
#[tokio::test]
async fn historical_cast_both_thread_kinds_and_lorebook_tombstones() {
    let (da, db) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(da.path()), test_db(db.path()));
    init(&a).await;
    a.execute_write(|tx|{
        tx.execute_batch("INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at) VALUES('l','lorebook','L','a','{}','{}',0,1);
        INSERT INTO story_library_links VALUES('s',NULL,1,1);
        INSERT INTO story_lorebooks VALUES('s','l',1);
        INSERT INTO story_threads VALUES('modern','s','group:x','group','Room','[\"a\"]',0,1,2,NULL);
        INSERT INTO threads VALUES('legacy','s','group:x','chat',1);")?;
        Ok(())
    }).await.unwrap();
    let active = export(&a).await;
    import(&b, active.clone()).await;
    b.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO thread_prefs VALUES('s','legacy','{}');
        INSERT INTO thread_read_states VALUES('s','modern','a',1,1);",
        )?;
        Ok(())
    })
    .await
    .unwrap();
    a.execute_write(|tx| {
        tx.execute_batch(
            "DELETE FROM story_lorebooks;
            UPDATE threads SET id='legacy-next',skin='phone';
            UPDATE story_threads SET id='modern-next';",
        )?;
        soft_delete(tx, "person", "a")?;
        soft_delete(tx, "story", "s")?;
        Ok(())
    })
    .await
    .unwrap();
    let deleted = export(&a).await;
    let wire = serde_json::to_value(&deleted).unwrap();
    let story = &wire["stories"][0];
    for group in [
        "castMembers",
        "threads",
        "legacyThreads",
        "lorebookBindings",
    ] {
        assert_eq!(
            story[group][0]["provenance"]["payloadSha256"]
                .as_str()
                .unwrap()
                .len(),
            64
        );
    }
    assert!(story["lorebookBindings"][0]["provenance"]["deletedAt"].is_number());
    import(&b, deleted.clone()).await;
    import(&b, active).await;
    b.execute_read(|tx| {
        assert!(tx
            .prepare("SELECT 1 FROM thread_prefs WHERE thread_id='legacy-next'")?
            .exists([])?);
        assert!(tx
            .prepare("SELECT 1 FROM thread_read_states WHERE thread_id='modern-next'")?
            .exists([])?);
        Ok(())
    })
    .await
    .unwrap();
    let dc = tempdir().unwrap();
    let c = test_db(dc.path());
    import(&c, deleted).await;
    for db in [b, c] {
        db.execute_read(|tx|{
            assert_eq!(tip_seq_including_deleted(tx,"s")?,1);
            assert!(tip_seq(tx,"s").is_err());
            assert!(memory_core::winners_including_deleted(tx,"s",None)?.is_empty());
            assert!(!tx.prepare("SELECT 1 FROM story_lorebooks")?.exists([])?);
            assert!(tx.prepare("SELECT 1 FROM story_library_links WHERE zone1_cutoff_seq=1")?.exists([])?);
            assert!(tx.prepare("SELECT 1 FROM threads WHERE skin='phone'")?.exists([])?);
            assert_eq!(tx.query_row("SELECT count(*) FROM sync_entity_provenance WHERE entity_kind IN ('legacy_thread','story_thread')",[],|r|r.get::<_,i64>(0))?,2);
            Ok(())
        }).await.unwrap();
        export(&db).await;
    }
}
