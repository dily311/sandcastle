use super::*;
use story_core::*;
mod convergence;
mod v18;

#[tokio::test]
async fn trash_gallery_and_purge_preserve_shared_pending_and_device_images() {
    let home = tempfile::tempdir().unwrap();
    let db = test_db(home.path());
    fn hash(i: u8) -> String {
        format!("{i:064x}")
    }
    db.execute_write(|tx| {
        for i in 1..=7 {
            tx.execute("INSERT INTO sync_blobs VALUES(?, 'image/png', 8, 1)", [hash(i)])?;
        }
        let assets = serde_json::json!({"assets":{"avatarBlobSha256":hash(1),"expressions":{"a":hash(2),"b":hash(3),"c":hash(4),"d":hash(5)}}});
        tx.execute("INSERT INTO person(id,kind,name,meta_json,deleted_at,created_at,updated_at) VALUES('a','character','A',?,1,1,1)", [assets.to_string()])?;
        tx.execute("INSERT INTO person(id,kind,name,card_json,meta_json,deleted_at,created_at,updated_at) VALUES('b','persona','B',?,?,1,1,1)", (serde_json::json!({"image":hash(6)}).to_string(),serde_json::json!({"phoneProfile":{"cover":hash(7)}}).to_string()))?;
        tx.execute("INSERT INTO person(id,kind,name,meta_json,created_at,updated_at) VALUES('c','character','C',?,1,1)", [serde_json::json!({"avatar":hash(2)}).to_string()])?;
        tx.execute("INSERT INTO story(id,title,persona_id,meta_json,clock_at,created_at,updated_at) VALUES('s','S','b',?,1,1,1)", [serde_json::json!({"background":hash(3)}).to_string()])?;
        tx.execute("INSERT INTO pending_image_results(request_id,ledger_key,input_fingerprint,status,prompt,blob_sha256,created_at,updated_at) VALUES('r','l','fp','pending_attach','p',?,1,1)", [hash(5)])?;
        let images = blobs::list_global_images(tx)?;
        assert_eq!(images.iter().filter(|b| b.in_trash).map(|b| b.sha256.clone()).collect::<Vec<_>>(), [1,4,6,7].map(hash));
        assert!(blob_in_use(tx, &hash(5))?);
        Ok(())
    }).await.unwrap();
    let (result, mut files) = purge_trash_with_protected(
        &db,
        std::sync::Arc::new(memory_core::MemoryMutationHook),
        PurgeScope::All,
        Default::default(),
        std::sync::Arc::new([hash(4)].into()),
    )
    .await
    .unwrap();
    assert_eq!(
        (result.purged_people, result.scrubbed_referenced_people),
        (1, 1)
    );
    files.sort();
    assert_eq!(files, [1, 6, 7].map(hash));
    db.execute_read(|tx| {
        assert!(tx.prepare("SELECT 1 FROM person WHERE id='b' AND name='[Purged]' AND card_json='{}' AND meta_json='{}'")?.exists([])?);
        assert_eq!(blobs::list_global_images(tx)?.into_iter().map(|b| b.sha256).collect::<Vec<_>>(),[2,3,4,5].map(hash));
        assert_eq!(deleted_blobs(tx)?.len(),3);
        Ok(())
    }).await.unwrap();
    assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
}

#[tokio::test]
async fn pending_image_results_upgrade_from_v20_and_v21() {
    for version in [20, 21] {
        let dir = tempfile::tempdir().unwrap();
        let db = StoryDbActor::open_file(
            dir.path().join("story.db"),
            migrations().into_iter().take(version).collect(),
        )
        .unwrap();
        let id = db
            .execute_read(move |tx| {
                assert!(!tx
                    .prepare("SELECT 1 FROM sqlite_master WHERE name='pending_image_results'")?
                    .exists([])?);
                Ok(tx.query_row(
                    "SELECT database_id FROM story_meta WHERE schema_version=?",
                    [version as i64],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
        let db = test_db(dir.path());
        db.execute_write(move |tx| {
            assert!(tx.prepare("SELECT 1 FROM story_meta WHERE database_id=? AND schema_version=24")?.exists([id])?);
            let insert = "INSERT INTO pending_image_results(request_id,ledger_key,input_fingerprint,status,prompt,story_id,
                anchor_seq,anchor_event_uid,anchor_event_rev,anchor_at_ms,visibility_epoch,restore_generation,persona_id,
                blob_sha256,mime_type,byte_len,seed,event_seq,result_json,error_code,dispatched_at,created_at,updated_at)
                VALUES(?1,?2,'fp',?3,'prompt',NULL,NULL,NULL,NULL,NULL,10,1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,1)";
            for status in ["in_flight","pending_attach","attached","failed","uncertain"] {
                tx.execute(insert,[status,status,status])?;
            }
            assert!(tx.execute(insert,["new","ledger","unknown"]).is_err());
            assert!(tx.execute(insert,["new","attached","failed"]).is_err());
            assert!(tx.execute(insert,["attached","new","failed"]).is_err());
            assert!(story_core::memory_provenance_installed(tx)?);
            Ok(())
        }).await.unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
    }
}

#[tokio::test]
async fn memory_assistant_provenance_upgrade_from_v21_and_v22() {
    for version in [21, 22] {
        let dir = tempfile::tempdir().unwrap();
        let db = StoryDbActor::open_file(
            dir.path().join("story.db"),
            migrations().into_iter().take(version).collect(),
        )
        .unwrap();
        let id = db
            .execute_read(move |tx| {
                assert!(!story_core::memory_provenance_installed(tx)?);
                Ok(tx.query_row(
                    "SELECT database_id FROM story_meta WHERE schema_version=?",
                    [version as i64],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
        let db = test_db(dir.path());
        db.execute_write(move |tx| {
            assert!(tx
                .prepare("SELECT 1 FROM story_meta WHERE database_id=? AND schema_version=24")?
                .exists([id])?);
            assert!(story_core::memory_provenance_installed(tx)?);
            tx.execute(
                "INSERT INTO memory_provenance_seal VALUES('world_fact','wf1','s','scene',5,1,0,'d','r','c',1,1,1)",
                [],
            )?;
            tx.execute(
                "INSERT INTO memory_provenance_deps VALUES('world_fact','wf1','short_term_note','n1','s')",
                [],
            )?;
            assert!(tx
                .execute(
                    "INSERT INTO memory_provenance_seal VALUES('world_fact','bad','s','scene',5,1,0,'d','r','c',2,1,1)",
                    [],
                )
                .is_err());
            Ok(())
        })
        .await
        .unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
    }
}

#[tokio::test]
async fn provider_api_keys_upgrade_from_v22_and_v23() {
    for version in [22, 23] {
        let dir = tempfile::tempdir().unwrap();
        let db = StoryDbActor::open_file(
            dir.path().join("story.db"),
            migrations().into_iter().take(version).collect(),
        )
        .unwrap();
        let id = db
            .execute_write(move |tx| {
                assert!(!provider_core::api_keys_table_installed(tx).unwrap());
                tx.execute_batch(
                    "INSERT INTO provider_profiles(id,name,provider_kind,base_url,default_model,secret_ref,max_context_tokens,max_output_tokens,enabled,created_at,updated_at,secret_bound_target)
                     VALUES('p-with-key','OpenAI','openai','https://api.openai.com/v1','gpt-4.1','ref-openai',128000,4096,1,100,200,'openai:https://api.openai.com/v1'),
                           ('p-unbound','Claude','claude','','claude-sonnet-4-5','ref-unused',200000,4096,1,100,200,NULL),
                           ('p-keyless','Gemini','gemini','','gemini-2.5-flash',NULL,200000,4096,1,100,200,NULL);",
                )?;
                Ok(tx.query_row(
                    "SELECT database_id FROM story_meta WHERE schema_version=?",
                    [version as i64],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
        let db = test_db(dir.path());
        db.execute_write(move |tx| {
            assert!(tx
                .prepare("SELECT 1 FROM story_meta WHERE database_id=? AND schema_version=24")?
                .exists([id])?);
            assert!(provider_core::api_keys_table_installed(tx).unwrap());
            let (p1, r1) = provider_core::profile_metadata(tx, "p-with-key").unwrap();
            assert!(p1.has_secret);
            assert_eq!(r1.as_deref(), Some("ref-openai"));
            assert_eq!(p1.api_keys.len(), 1);
            assert_eq!(p1.active_key_id.as_deref(), Some("p-with-key"));
            assert_eq!(p1.api_keys[0].label, "");
            assert!(p1.api_keys[0].is_active);
            assert_eq!(p1.api_keys[0].sort_order, 0);
            assert_eq!((p1.api_keys[0].created_at_ms, p1.api_keys[0].updated_at_ms), (100, 200));

            let (p2, _) = provider_core::profile_metadata(tx, "p-unbound").unwrap();
            assert!(!p2.has_secret && p2.api_keys.is_empty() && p2.active_key_id.is_none());
            let (p3, _) = provider_core::profile_metadata(tx, "p-keyless").unwrap();
            assert!(!p3.has_secret && p3.api_keys.is_empty() && p3.active_key_id.is_none());

            assert!(tx
                .execute(
                    "INSERT INTO provider_api_keys VALUES('dup','p-with-key','2','ref-2','openai:https://api.openai.com/v1',1,1,200,200)",
                    [],
                )
                .is_err());
            Ok(())
        })
        .await
        .unwrap();
        assert!(db.drain_and_close(std::time::Duration::from_secs(5)).await);
    }
}

#[tokio::test]
async fn migration_tracks_offline_mutations_and_cancelled_post_commit() {
    let dir = tempfile::tempdir().unwrap();
    let db = test_db(dir.path());
    db.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',1,1);
 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','A','a',0,1,1);
 INSERT INTO threads(id,story_id,channel,created_at) VALUES('t','s','scene',1);",
        )?;
        assert_eq!(
            tx.query_row("SELECT count(*) FROM sync_entity_provenance", [], |r| r
                .get::<_, u32>(0))?,
            3
        );
        Ok(())
    })
    .await
    .unwrap();
    let (ready, started) = tokio::sync::oneshot::channel();
    let (send, wait) = std::sync::mpsc::channel();
    let (done, finished) = tokio::sync::oneshot::channel();
    let job = db.clone();
    let task = tokio::spawn(async move {
        job.execute_control_write_with_post_commit(
            move |tx| {
                ready.send(()).unwrap();
                wait.recv().unwrap();
                bump_revision(tx)
            },
            move |n| done.send(*n).unwrap(),
        )
        .await
    });
    started.await.unwrap();
    task.abort();
    send.send(()).unwrap();
    assert_eq!(finished.await.unwrap(), 1);
    db.vacuum_into(dir.path().join("copy.db")).await.unwrap();
    assert!(dir.path().join("copy.db").is_file());
}

use crate::merge::{apply, Domain, Quota};
async fn export(db: &StoryDbActor) -> Domain {
    db.execute_read(crate::merge::snapshot).await.unwrap()
}
async fn import(db: &StoryDbActor, domain: Domain) -> crate::merge::Stats {
    db.execute_write(move |tx| apply(tx, &domain, "peer", "test", &mut Quota::default()))
        .await
        .unwrap()
}
pub(crate) fn append(tx: &StoryTransaction, story: &str, uid: &str) -> Result<EventRecord> {
    append_event(
        tx,
        AppendEventInput {
            story_id: story.into(),
            uid: Some(uid.into()),
            actor_id: Some("a".into()),
            channel: "scene".into(),
            kind: "user".into(),
            body: uid.into(),
            audience_ids: vec!["a".into()],
            at_ms: None,
            meta_json: None,
            place: None,
        },
    )
}
pub(crate) async fn init(db: &StoryDbActor) {
    db.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',1,1);
 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','A','a',0,1,1);",
        )?;
        append(tx, "s", "common")?;
        Ok(())
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn bidirectional_divergence_reparents_children_retires_override_and_routes_requests() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (test_db(a.path()), test_db(b.path()));
    init(&a).await;
    import(&b, export(&a).await).await;
    a.execute_write(|tx| {
        append(tx, "s", "winner")?;
        tx.execute("UPDATE event SET real_at_ms=1 WHERE uid='winner'", [])?;
        finalize_initial_event_hash(tx, "s", 2)
    })
    .await
    .unwrap();
    let child=b.execute_write(|tx|{
 append(tx,"s","user:loser")?;
 append(tx,"s","continuation")?;
 tx.execute_batch("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,user_override,origin_seq,created_rev,created_at,updated_at)
 VALUES('m','s','goal','g','old',1,2,1,1,1);
 INSERT INTO read_annotations(id,story_id,viewer_id,event_seq,event_rev,kind,created_at,updated_at) VALUES('ann','s','a',2,1,'bookmark',1,1)")?;
 tx.execute_batch("INSERT INTO memory_extraction_spans VALUES('span','s','scene',2,3,1,1);
 INSERT INTO memory_extraction_span_events VALUES('span',2);
 INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
 VALUES('normal','s','goal','n','old',3,1,1,1);")?;
 let child=fork_story(tx,"s",Some(3),"child")?.id;
 let grand=fork_story(tx,&child,Some(3),"grandchild")?.id;
 for id in [&child,&grand]{
 tx.execute("INSERT INTO memory_invalidations VALUES('short_term_note','normal',?,4,3)",[id])?;
 tx.execute("INSERT INTO memory_extraction_span_invalidations VALUES('span',?,4,2)",[id])?;
 }
 Ok(child)
 }).await.unwrap();
    let (da, db) = (export(&a).await, export(&b).await);
    assert_eq!(import(&b, da).await.forks, 1);
    assert_eq!(import(&a, db).await.forks, 1);
    let f=b.execute_read(move|tx|{
 let (f,e)=find_user_event_for_request(tx,"s","loser")?.unwrap();
 assert_eq!(e.seq,2);
 assert_eq!(story(tx,&child)?.parent_id.as_deref(),Some(f.as_str()));
 assert_eq!(winner(tx,&child,3)?.uid,"continuation");
 assert!(!tx.prepare("SELECT 1 FROM read_annotations WHERE story_id='s'")?.exists([])?);
 assert!(tx.prepare("SELECT 1 FROM read_annotations WHERE story_id=?")?.exists([&f])?);
 let retired=memory_core::winners_including_deleted(tx,"s",None)?;
 assert_eq!(retired.len(),2);
 assert!(retired.iter().all(|m|m.suppressed && !m.user_override && m.anchor==2 && m.id.starts_with("syncretire-")));
 assert!(memory_core::winners_including_deleted(tx,&f,None)?.iter().any(|m|m.user_override));
 for sql in ["SELECT count(*) FROM memory_invalidations i JOIN short_term_notes m ON i.memory_id=m.id WHERE m.story_id=? AND i.story_id<>'s'",
 "SELECT count(*) FROM memory_extraction_span_invalidations i JOIN memory_extraction_spans s ON i.span_id=s.id WHERE s.story_id=? AND i.story_id<>'s'"]{
 assert_eq!(tx.query_row(sql,[&f],|r|r.get::<_,i64>(0))?,2);
 }
 Ok(f)
 }).await.unwrap();
    let target = f.clone();
    b.execute_write(move |tx| append(tx, &target, "four"))
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(import(&a, export(&b).await).await.forks, 0);
        assert_eq!(import(&b, export(&a).await).await.forks, 0);
    }
    for db in [a, b] {
        let f = f.clone();
        db.execute_read(move |tx| {
            assert_eq!(winner(tx, "s", 2)?.uid, "winner");
            assert_eq!(winner(tx, &f, 2)?.uid, "user:loser");
            assert_eq!(winner(tx, &f, 3)?.uid, "continuation");
            assert_eq!(winner(tx, &f, 4)?.uid, "four");
            assert_eq!(
                tx.query_row("SELECT count(*) FROM event WHERE seq=1", [], |r| r
                    .get::<_, i64>(0))?,
                1
            );
            assert_eq!(
                tx.query_row(
                    "SELECT count(*) FROM event_body_fts WHERE event_body_fts MATCH 'continuation'",
                    [],
                    |r| r.get::<_, i64>(0)
                )?,
                1
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn empty_value_sync_conflict_probe() {
    // 1) Both devices empty -> 0 conflicts
    let e1 = tempfile::tempdir().unwrap();
    let e2 = tempfile::tempdir().unwrap();
    let (db_e1, db_e2) = (test_db(e1.path()), test_db(e2.path()));
    let s_empty = import(&db_e2, export(&db_e1).await).await;
    assert_eq!(
        (s_empty.events, s_empty.forks, s_empty.conflicts),
        (0, 0, 0)
    );

    // 2) Device A populated (with empty optional fields: place=None, meta_json="{}", card_json="{}"),
    //    Device B completely empty -> pull + push back -> 0 conflicts
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let (a, b) = (test_db(a_dir.path()), test_db(b_dir.path()));
    init(&a).await;
    let st_pull = import(&b, export(&a).await).await;
    assert_eq!((st_pull.forks, st_pull.conflicts), (0, 0));
    let st_back = import(&a, export(&b).await).await;
    assert_eq!(
        (st_back.events, st_back.forks, st_back.conflicts),
        (0, 0, 0)
    );

    // 3) Both devices independently save IDENTICAL empty/default entity values
    //    (e.g. story_era_settings='modern'/'{}', story_library_links with preset=NULL & empty lorebooks)
    //    at different timestamps (different updated_at, different device_id) -> check if false conflict triggers!
    a.execute_write(|tx| {
        set_era(tx, "s", "modern", "{}")?;
        story_bind_library(tx, "s", None, &[])?;
        Ok(())
    })
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    b.execute_write(|tx| {
        set_era(tx, "s", "modern", "{}")?;
        story_bind_library(tx, "s", None, &[])?;
        Ok(())
    })
    .await
    .unwrap();

    let st_ab = import(&b, export(&a).await).await;
    let st_ba = import(&a, export(&b).await).await;
    assert_eq!(
        st_ab.conflicts, 0,
        "identical empty/default entities must NOT trigger false entity_lww_resolved conflicts"
    );
    assert_eq!(
        st_ba.conflicts, 0,
        "identical empty/default entities must NOT trigger false entity_lww_resolved conflicts on reverse sync"
    );

    // 4) Genuine semantic divergence on an entity MUST still record entity_lww_resolved!
    a.execute_write(|tx| {
        set_era(tx, "s", "historical_letter", r#"{"scene":"Salon"}"#)?;
        Ok(())
    })
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    b.execute_write(|tx| {
        set_era(tx, "s", "fantasy_scroll", r#"{"scene":"Tower"}"#)?;
        Ok(())
    })
    .await
    .unwrap();
    let st_real = import(&a, export(&b).await).await;
    assert_eq!(
        st_real.conflicts, 1,
        "genuine semantic divergence on entity must still record 1 entity_lww_resolved conflict"
    );
}

async fn trash_and_purge(db: &StoryDbActor, id: &str) {
    let id = id.to_owned();
    let item = TrashKey {
        entity_kind: "story".into(),
        id: id.clone(),
    };
    db.execute_write(move |tx| soft_delete(tx, "story", &id))
        .await
        .unwrap();
    let hook = std::sync::Arc::new(memory_core::MemoryMutationHook);
    let done = purge_trash(db, hook, PurgeScope::Items(vec![item]), Default::default())
        .await
        .unwrap();
    assert_eq!((done.purged_stories, done.skipped), (1, 0));
}
#[tokio::test]
async fn a_purge_never_reaches_an_item_restored_or_trashed_again_since_it_was_listed() {
    let dir = tempfile::tempdir().unwrap();
    let db = test_db(dir.path());
    init(&db).await;
    let key = TrashKey {
        entity_kind: "story".into(),
        id: "s".into(),
    };
    let seen = {
        let key = key.clone();
        db.execute_write(move |tx| {
            soft_delete(tx, "story", "s")?;
            trashed_at(tx, &key)
        })
        .await
        .unwrap()
    };
    assert!(seen.is_some());
    let k = key.clone();
    let skipped = db
        .execute_write(move |tx| {
            tx.execute("UPDATE story SET deleted_at=NULL WHERE id='s'", [])?;
            let restored = purge_if_still_trashed(tx, &memory_core::MemoryMutationHook, &k, seen)?;
            tx.execute(
                "UPDATE story SET deleted_at=?1 WHERE id='s'",
                [seen.unwrap() + 1],
            )?;
            let again = purge_if_still_trashed(tx, &memory_core::MemoryMutationHook, &k, seen)?;
            Ok((restored.skipped, again.skipped, again.purged_stories))
        })
        .await
        .unwrap();
    assert_eq!(skipped, (1, 1, 0));
    let done = db
        .execute_write(move |tx| {
            let now = trashed_at(tx, &key)?;
            purge_if_still_trashed(tx, &memory_core::MemoryMutationHook, &key, now)
        })
        .await
        .unwrap();
    assert_eq!((done.purged_stories, done.skipped), (1, 0));
}

async fn remember(db: &StoryDbActor) {
    db.execute_write(|tx| {
        append(tx, "s", "second")?;
        memory_core::upsert_world_fact(
            tx,
            memory_core::UpsertWorldFactInput {
                story_id: "s".into(),
                kind: "event".into(),
                fact_key: "k".into(),
                title: "secret".into(),
                detail: "secret".into(),
                status: None,
                origin_seq: Some(1),
                story_date: None,
                volatile: None,
                witness_ids: None,
            },
        )?;
        tx.execute(
            "INSERT INTO memory_generation_usages VALUES('s',2,0,'world_fact','k','label','')",
            [],
        )?;
        Ok(())
    })
    .await
    .unwrap();
}
async fn leftovers(db: &StoryDbActor, id: &'static str) -> (i64, i64) {
    db.execute_read(move |tx| {
        let n = |sql: &str| tx.query_row(sql, [id], |r| r.get(0));
        Ok((
            n("SELECT count(*) FROM event WHERE story_id=? AND (NOT purged OR body<>'')")?,
            n("SELECT count(*) FROM memory_versions WHERE story_id=?")?,
        ))
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn purged_story_stays_synchronizable_restorable_and_leaves_nothing_behind() {
    let (a_dir, b_dir, out) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (a, b) = (test_db(a_dir.path()), test_db(b_dir.path()));
    init(&a).await;
    remember(&a).await;
    import(&b, export(&a).await).await;
    b.execute_write(|tx| {
        append(tx, "s", "unseen by a")?;
        Ok(())
    })
    .await
    .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    trash_and_purge(&a, "s").await;
    assert_eq!(leftovers(&a, "s").await, (0, 0));

    let archive = out.path().join("a.scbackup");
    let snapshot = {
        let home = a_dir.path().to_owned();
        a.execute_read(move |tx| crate::backup::snapshot(tx, &home, &Default::default()))
            .await
            .unwrap()
    };
    crate::backup::export(snapshot, a_dir.path(), &archive, None).unwrap();
    crate::backup::read(a_dir.path(), &archive, None).unwrap();

    // A bundle written before the other device learned of the purge must not revive anything.
    import(&a, export(&b).await).await;
    assert_eq!(leftovers(&a, "s").await, (0, 0));
    import(&b, export(&a).await).await;
    assert_eq!(leftovers(&b, "s").await, (0, 0));
    import(&a, export(&b).await).await;
    assert_eq!(leftovers(&a, "s").await, (0, 0));
    assert_eq!(import(&b, export(&a).await).await.forks, 0);
}

#[tokio::test]
async fn purged_parent_is_erased_once_its_last_branch_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let db = test_db(dir.path());
    init(&db).await;
    remember(&db).await;
    let (mid, leaf) = db
        .execute_write(|tx| {
            let mid = fork_story(tx, "s", Some(2), "mid")?.id;
            let leaf = fork_story(tx, &mid, Some(2), "leaf")?.id;
            Ok((mid, leaf))
        })
        .await
        .unwrap();
    trash_and_purge(&db, "s").await;
    trash_and_purge(&db, &mid).await;
    assert_eq!(leftovers(&db, "s").await, (2, 1));
    let reader = leaf.clone();
    db.execute_read(move |tx| {
        assert_eq!(winner(tx, &reader, 1)?.body, "common");
        Ok(())
    })
    .await
    .unwrap();
    trash_and_purge(&db, &leaf).await;
    assert_eq!(leftovers(&db, "s").await, (0, 0));
    export(&db).await;
}

#[tokio::test]
async fn several_stories_are_trashed_together_then_picked_or_emptied() {
    let dir = tempfile::tempdir().unwrap();
    let db = test_db(dir.path());
    init(&db).await;
    let hook = std::sync::Arc::new(memory_core::MemoryMutationHook);
    let ids = db
        .execute_write(|tx| {
            let mut ids = vec!["s".to_owned()];
            for title in ["b", "c", "d"] {
                ids.push(fork_story(tx, "s", Some(1), title)?.id);
            }
            Ok(ids)
        })
        .await
        .unwrap();
    let live = || async {
        db.execute_read(|tx| list_stories(tx, false))
            .await
            .unwrap()
            .len()
    };
    let trashed = || async {
        let list = db.execute_read(|tx| list_trash(tx, 30, now_ms())).await;
        list.unwrap().len()
    };

    // One wrong pick leaves every story where it was.
    let mut wrong = ids.clone();
    wrong.push("ghost".into());
    let err = db
        .execute_write(move |tx| soft_delete_all(tx, "story", &wrong))
        .await
        .unwrap_err();
    assert_eq!(err.code(), "STORY_NOT_FOUND");
    assert_eq!((live().await, trashed().await), (4, 0));

    let picked = ids[..3].to_vec();
    db.execute_write(move |tx| soft_delete_all(tx, "story", &picked))
        .await
        .unwrap();
    assert_eq!((live().await, trashed().await), (1, 3));

    // Selected items go. One that was already gone is only counted, so a retry is harmless.
    let pick = |id: &str| TrashKey {
        entity_kind: "story".into(),
        id: id.into(),
    };
    for expected in [(2, 0), (0, 2)] {
        let scope = PurgeScope::Items(vec![pick(&ids[0]), pick(&ids[1])]);
        let done = purge_trash(&db, hook.clone(), scope, Default::default())
            .await
            .unwrap();
        assert_eq!((done.purged_stories, done.skipped), expected);
    }
    // Emptying ignores the 30 days, and never touches what is not in the trash.
    let fresh = PurgeScope::Expired {
        retention_days: 30,
        now: now_ms(),
    };
    assert_eq!(
        purge_trash(&db, hook.clone(), fresh, Default::default())
            .await
            .unwrap()
            .purged_stories,
        0
    );
    let done = purge_trash(&db, hook, PurgeScope::All, Default::default())
        .await
        .unwrap();
    assert_eq!(
        (done.purged_stories, trashed().await, live().await),
        (1, 0, 1)
    );
    let survivor = ids[3].clone();
    db.execute_read(move |tx| winner(tx, &survivor, 1))
        .await
        .unwrap();
    export(&db).await;
}

#[tokio::test]
async fn relocation_moves_held_replies_and_generation_groups_with_their_request() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (test_db(a.path()), test_db(b.path()));
    init(&a).await;
    import(&b, export(&a).await).await;
    a.execute_write(|tx| {
        append(tx, "s", "winner")?;
        tx.execute("UPDATE event SET real_at_ms=1 WHERE uid='winner'", [])?;
        finalize_initial_event_hash(tx, "s", 2)
    })
    .await
    .unwrap();
    let draft = b
        .execute_write(|tx| {
            append(tx, "s", "user:loser")?;
            tx.execute_batch(
                "INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
                 VALUES('note','s','goal','n','old',2,1,1,1);",
            )?;
            let reply = |story: &str, body: &str| AppendEventInput {
                story_id: story.into(),
                uid: None,
                actor_id: None,
                channel: "scene".into(),
                kind: "assistant".into(),
                body: body.into(),
                audience_ids: vec!["a".into()],
                at_ms: None,
                meta_json: None,
                place: None,
            };
            let draft = insert_held_draft(tx, "held-try", &reply("s", "held"), "channel_advanced", 1, 2, HeldMode::REPLY)?;
            insert_receipt(tx, "held-task", "loser", "held-try", GenerationTarget::Held(&draft), "{}")?;
            tx.execute(
                "INSERT INTO held_draft_memory_usages VALUES(?,0,'short_term_note','note','n','')",
                [&draft],
            )?;
            for (attempt, group, request) in [("moved-try", "moved", "loser"), ("stay-try", "stay", "other")] {
                save_partial_reply(
                    tx,
                    &PartialReply {
                        attempt_id: attempt.into(),
                        group: group.into(),
                        task_id: format!("{group}-task"),
                        request_id: request.into(),
                        story_id: "s".into(),
                        channel: "scene".into(),
                        mode: "reply".into(),
                        generation_snapshot_json: "{}".into(),
                        reply_classification: "reply_text".into(),
                        reply_text: "words".into(),
                        dispatches_json: "[]".into(),
                        ..Default::default()
                    },
                )?;
                advance_frontier(tx, group, "s", &format!("{group}-task"), attempt)?;
                reserve(
                    tx,
                    &Reservation {
                        op_id: request.into(),
                        op_kind: "initial".into(),
                        group: group.into(),
                        story_id: "s".into(),
                        predecessor_attempt_id: None,
                        expected_task_fingerprint: Some("f".into()),
                        task_id: None,
                        status: "reserved".into(),
                    },
                )?;
                settle_reservation(tx, request, "registered", Some(&format!("{group}-task")))?;
            }
            Ok(draft)
        })
        .await
        .unwrap();
    assert_eq!(import(&b, export(&a).await).await.forks, 1);
    b.execute_write(move |tx| {
        let (f, _) = find_user_event_for_request(tx, "s", "loser")?.unwrap();
        assert_ne!(f, "s");
        let held = held_draft(tx, &draft)?;
        assert_eq!(
            (held.story_id.as_str(), held.status.as_str()),
            (f.as_str(), "pending")
        );
        assert!(list_held_drafts(tx, "s", true)?.is_empty());
        assert_eq!(
            tx.query_row(
                "SELECT held_draft_id FROM generation_receipts WHERE request_id='loser'",
                [],
                |r| r.get::<_, String>(0)
            )?,
            draft
        );
        let usage: String = tx.query_row(
            "SELECT memory_id FROM held_draft_memory_usages WHERE draft_id=?",
            [&draft],
            |r| r.get(0),
        )?;
        assert_ne!(usage, "note");
        assert!(tx
            .prepare("SELECT 1 FROM short_term_notes WHERE id=? AND story_id=?")?
            .exists([&usage, &f])?);

        let moved = partial_reply(tx, "moved-try")?.unwrap();
        assert_eq!(moved.story_id, f);
        assert_eq!(
            moved.retired_reason.as_deref(),
            Some("sync_conflict_relocated")
        );
        assert!(moved.retired_at.is_some() && !moved.open());
        assert_eq!(frontier(tx, "moved")?.unwrap().story_id, f);
        assert_eq!(reservation(tx, "loser")?.unwrap().story_id, f);
        let stay = partial_reply(tx, "stay-try")?.unwrap();
        assert_eq!(stay.story_id, "s");
        assert!(stay.open());
        let shown: Vec<String> = frontier_partial_replies(tx, "s", "scene")?
            .into_iter()
            .map(|p| p.attempt_id)
            .collect();
        assert_eq!(shown, vec!["stay-try".to_owned()]);
        assert!(frontier_partial_replies(tx, &f, "scene")?.is_empty());

        save_partial_reply(
            tx,
            &PartialReply {
                attempt_id: "native-try".into(),
                group: "moved".into(),
                task_id: "native-task".into(),
                request_id: "native".into(),
                story_id: f.clone(),
                channel: "scene".into(),
                mode: "reply".into(),
                generation_snapshot_json: "{}".into(),
                reply_classification: "reply_text".into(),
                reply_text: "on the branch".into(),
                dispatches_json: "[]".into(),
                ..Default::default()
            },
        )?;
        advance_frontier(tx, "moved", &f, "native-task", "native-try")?;
        let native: Vec<String> = frontier_partial_replies(tx, &f, "scene")?
            .into_iter()
            .map(|p| p.attempt_id)
            .collect();
        assert_eq!(native, vec!["native-try".to_owned()]);
        assert!(frontier_partial_replies(tx, "s", "scene")?
            .iter()
            .all(|p| p.group != "moved"));
        Ok(())
    })
    .await
    .unwrap();
}
