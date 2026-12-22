use super::*;
use crate::{blobs::Blob, test_db};
use story_core::{append_event, mutate_event, AppendEventInput, EventMutation, StoryDbActor};
use tempfile::tempdir;

async fn seed(db: &StoryDbActor) {
    db.execute_write(|tx|{
        tx.execute_batch("
            INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('p','persona','Reader',1,1);
            INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','Book','p',0,1,1);
            INSERT INTO provider_profiles VALUES('profile','Archive','fake','','model','DO-NOT-EXPORT',10,2,1,2,3,'BOUND-SECRET');
            UPDATE sync_device_config SET passphrase_secret_ref='LOCAL-SECRET';
            UPDATE budget_policy SET daily_limit_microusd=45;
        ")?;
        append_event(tx,AppendEventInput{story_id:"s".into(),uid:Some("original".into()),actor_id:Some("p".into()),
            channel:"scene".into(),kind:"user".into(),body:"archival phrase".into(),audience_ids:vec!["p".into()],
            at_ms:None,meta_json:None,place:None})?;
        Ok(())
    }).await.unwrap();
}

async fn memory(db: &StoryDbActor) {
    db.execute_write(|tx|{
        tx.execute_batch("
            INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at) VALUES
            ('before','s','goal','key','first',0,2,1,2),('after','s','goal','key','latest',1,3,1,3),
            ('manual','s','rule','manual','manual',0,4,1,4);
            INSERT INTO short_term_note_witnesses VALUES('manual','p');
            INSERT INTO memory_auto_origins VALUES('short_term_note','after');
            INSERT INTO world_facts(id,story_id,kind,fact_key,title,origin_seq,created_rev,created_at,updated_at)
              VALUES('fact','s','place','city','London',1,5,1,1);
            INSERT INTO character_beliefs(id,story_id,owner_id,topic_key,value,origin_fact_id,origin_seq,created_rev,updated_at)
              VALUES('belief','s','p','day','Friday','fact',0,6,1);
            INSERT INTO memory_extraction_spans VALUES('span','s','scene',1,1,6,1);
            INSERT INTO memory_extraction_span_events VALUES('span',1);
            INSERT INTO memory_generation_usages VALUES('s',1,0,'short_term_note','manual','label','');
            UPDATE story_meta SET revision=6;
        ")?;
        Ok(())
    }).await.unwrap();
}
async fn plain(db: &StoryDbActor) -> Archive {
    let mut data = db.execute_read(snapshot).await.unwrap();
    data.manifest.payload_sha256 = sha(&data.jsonl);
    validate(data.manifest, &data.jsonl).unwrap()
}
async fn apply(db: &StoryDbActor, a: Archive) -> Restored {
    db.execute_write(move |tx| merge(tx, a)).await.unwrap()
}

#[tokio::test]
async fn local_winner_blocks_suppressed_invalidated_expired_and_older_histories() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;
    apply(&b, plain(&a).await).await;
    for (db, remote) in [(&a, true), (&b, false)] {
        db.execute_write(move|tx|{
            for key in ["suppressed","invalidated","expired","older","newer"] {
                if remote {
                    tx.execute("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
                        VALUES(?1||'-early','s','goal',?1,'early',0,2,1,8)",[key])?;
                    tx.execute("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,status,suppressed,origin_seq,created_rev,created_at,updated_at)
                        VALUES(?1,'s','goal',?1,'latest',CASE ?1 WHEN 'expired' THEN 'expired' ELSE 'active' END,
                        ?1='suppressed',0,3,1,CASE ?1 WHEN 'older' THEN 4 ELSE 9 END)",[key])?;
                }else {
                    tx.execute("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
                        VALUES(?1||'-local','s','goal',?1,'mine',0,2,1,5)",[key])?;
                }
            }
            if remote {
                tx.execute("INSERT INTO memory_invalidations VALUES('short_term_note','invalidated','s',4,1)",[])?;
            }
            tx.execute("UPDATE story_meta SET revision=4",[])?;
            Ok(())
        }).await.unwrap();
    }
    assert_eq!(apply(&b, plain(&a).await).await.memory_items_restored, 2);
    b.execute_read(|tx| {
        assert_eq!(count(tx, "short_term_notes")?, 7);
        for w in memory_core::winners_including_deleted(tx, "s", None)? {
            assert!(w.id.ends_with("-local") || w.id == "newer");
        }
        assert_eq!(count(tx, "memory_invalidations")?, 0);
        Ok(())
    })
    .await
    .unwrap();
}

async fn dependencies(a: &StoryDbActor) -> String {
    a.execute_write(|tx|{
        let child=story_core::fork_story(tx,"s",1,"Fork")?.id;
        tx.execute("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
            VALUES('note',?,'goal','goal','text',1,3,1,8)",[&child])?;
        tx.execute("INSERT INTO short_term_note_sources VALUES('note',?,1)",[&child])?;
        tx.execute_batch("
            INSERT INTO episodes(id,lineage_id,story_id,start_seq,end_seq,created_rev,story_date,title,summary,created_at,updated_at)
            VALUES('ep','epl','s',1,1,4,'day','title','summary',1,1);
            INSERT INTO episode_witnesses VALUES('ep','p');
            INSERT INTO arcs(id,lineage_id,story_id,tier,start_seq,end_seq,created_rev,start_date,end_date,title,created_at,updated_at)
            VALUES('arc','al','s',2,1,1,5,'date','date','arc',1,1),
                  ('arc2','al','s',2,1,1,6,'date','date','renamed',1,2);
            INSERT INTO arc_version_sources VALUES('arc2','arc');
            INSERT INTO arc_blocks(id,lineage_id,arc_id,arc_lineage_id,story_id,start_seq,end_seq,witness_key,created_rev,summary,created_at,updated_at)
            VALUES('block','bl','arc','al','s',1,1,'p',5,'text',1,1);
            INSERT INTO arc_block_witnesses VALUES('block','p');
            INSERT INTO arc_block_memberships VALUES('arc','block'),('arc2','block');
            INSERT INTO memory_edges VALUES('episode','epl','arc_block','bl','s');
            INSERT INTO memory_version_edges VALUES('episode','ep','arc_block','block','s',5);
            INSERT INTO memory_sources VALUES('episode','ep','s',1),('arc_block','block','s',1);
            UPDATE story_meta SET revision=6;")?;
        Ok(child)
    }).await.unwrap()
}

#[tokio::test]
async fn dependencies_and_inherited_event_anchors_survive_merge_and_replay() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;
    let child = dependencies(&a).await;
    let first = apply(&b, plain(&a).await).await;
    assert_eq!(first.memory_items_restored, 5);
    assert_eq!(apply(&b, plain(&a).await).await.memory_items_restored, 0);
    b.execute_read(move |tx| {
        assert!(tx
            .prepare("SELECT 1 FROM short_term_note_sources WHERE story_id=? AND event_seq=1")?
            .exists([child])?);
        for table in [
            "arc_block_witnesses",
            "episode_witnesses",
            "memory_edges",
            "memory_version_edges",
            "arc_version_sources",
        ] {
            assert_eq!(count(tx, table)?, 1, "{table}");
        }
        assert_eq!(count(tx, "arc_block_memberships")?, 2);
        assert_eq!(count(tx, "memory_sources")?, 2);
        integrity(tx)
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn scbk_plain_scrubs_secrets_and_checks_length_counts_blob_and_paths() {
    let data = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let db = test_db(data.path());
    seed(&db).await;
    let blob = b"file";
    let hash = sha(blob);
    blobs::stage(data.path(), &hash, blob).unwrap();
    db.execute_write(move |tx| {
        tx.execute("INSERT INTO sync_blobs VALUES(?,'text/plain',4,3)", [hash])?;
        Ok(())
    })
    .await
    .unwrap();
    let path = outside.path().join("book.scbackup");
    let out = export(
        db.execute_read(snapshot).await.unwrap(),
        data.path(),
        &path,
        None,
    )
    .unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(out.archive_sha256, sha(&bytes));
    assert_eq!(out.byte_len, bytes.len() as u64);
    assert_eq!(&bytes[..8], b"SCBK\x01\x00\x00\x00");
    for needle in [
        "DO-NOT-EXPORT",
        "BOUND-SECRET",
        "LOCAL-SECRET",
        "budget_ledger",
    ] {
        assert!(!String::from_utf8_lossy(&bytes).contains(needle));
    }
    let a = read(data.path(), &path, None).unwrap();
    let fresh = tempdir().unwrap();
    a.stage(fresh.path()).unwrap();
    assert_eq!(blobs::read(fresh.path(), &sha(blob)).unwrap(), blob);
    assert!(read(data.path(), &data.path().join("story.db"), None).is_err());
    assert!(export(
        db.execute_read(snapshot).await.unwrap(),
        data.path(),
        &data.path().join("bad"),
        None
    )
    .is_err());
    for i in [0, 4, 6, 7, 8, 9, 11, bytes.len() - 1] {
        bytes[i] ^= 0x80;
        assert!(decode(&bytes, None).is_err());
        bytes[i] ^= 0x80;
    }
    let mut wrong = bytes.clone();
    let start = wrong
        .windows(15)
        .position(|s| s == b"\"eventsCount\":1")
        .unwrap();
    wrong[start + 14] = b'2';
    assert!(decode(&wrong, None).is_err());
    bytes.push(1);
    assert!(decode(&bytes, None).is_err());
    let mut bad = db.execute_read(snapshot).await.unwrap();
    bad.manifest.blobs_count = 1;
    append_line(
        &mut bad.jsonl,
        "blob",
        &[sha(b"bad").into(), STANDARD.encode(b"bad").into()],
    )
    .unwrap();
    assert!(validate(bad.manifest, &bad.jsonl).is_err());
}

#[tokio::test]
async fn encrypted_aad_kdf_and_replace_preserve_local_ledger_and_peer_pin() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;
    memory(&a).await;
    let outside = tempdir().unwrap();
    let path = outside.path().join("book.scbackup");
    let pass = Some("test passphrase");
    let out = export(
        a.execute_read(snapshot).await.unwrap(),
        source.path(),
        &path,
        pass,
    )
    .unwrap();
    assert!(out.manifest.encrypted);
    let mut trailing = std::fs::read(&path).unwrap();
    trailing.push(0);
    assert!(decode(&trailing, pass).is_err());
    let bytes = std::fs::read(&path).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("archival phrase"));
    assert!(matches!(
        decode(&bytes, None),
        Err(StoryCoreError::Domain("BACKUP_PASSPHRASE_REQUIRED"))
    ));
    for (needle, byte) in [
        ("65536", b'5'),
        ("\"kdfSaltB64\":\"", b'!'),
        ("\"deviceId\":\"", b'X'),
    ] {
        let mut corrupt = bytes.clone();
        let at = bytes
            .windows(needle.len())
            .position(|s| s == needle.as_bytes())
            .unwrap();
        corrupt[if needle == "65536" {
            at
        } else {
            at + needle.len()
        }] = byte;
        assert!(decode(&corrupt, pass).is_err());
    }
    // The fresh store has no keyring and does not know the source device.
    let archive = read(dest.path(), &path, pass).unwrap();
    let prior=b.execute_write(|tx|{
        tx.execute_batch("
            INSERT INTO provider_profiles VALUES('profile','Prior','fake','','model','old',10,2,1,2,3,'target'),
                ('orphan','Local','fake','','model','old',10,2,1,2,3,'target');
            INSERT INTO budget_ledger(id,request_id,profile_id,call_kind,status,estimated_microusd,created_at) VALUES
                ('a','a','profile','utility','reserved',1,1),('b','b','orphan','utility','reserved',1,1);
            INSERT INTO sync_peer_watermarks VALUES('t','g','peer',7,lower(hex(zeroblob(32))),1);
            INSERT INTO sync_target_state(target_key,key_generation_id,active_meta_version_tag,kdf_salt_b64,key_fingerprint,last_pushed_logical_digest,updated_at)
                VALUES('t','g','version','salt','0123456789abcdef',lower(hex(zeroblob(32))),1);
            INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('old','Prior',0,1,1);
            INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('old',1,'old',0,1,'scene','user','erased phrase');
            UPDATE story_meta SET revision=42;
        ")?;
        Ok(tx.query_row("SELECT device_id FROM sync_device_config",[],|r|r.get::<_,String>(0))?)
    }).await.unwrap();
    let path = dest.path().join("backups").join("story-pre-restore-42.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    b.vacuum_into(path.clone()).await.unwrap();
    assert!(path.is_file());
    let result = b
        .execute_control_write(move |tx| replace(tx, archive))
        .await
        .unwrap();
    assert_eq!(result.generation, 2);
    b.execute_read(move |tx|{
        assert_eq!(count(tx,"budget_ledger")?,2);
        assert_eq!(count(tx,"memory_versions")?,5);
        assert!(tx.prepare("SELECT 1 FROM story_meta WHERE revision=43 AND restore_generation=2")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM budget_policy WHERE daily_limit_microusd=45")?.exists([])?);
        assert!(!tx.prepare("SELECT 1 FROM provider_profiles WHERE secret_ref IS NOT NULL OR secret_bound_target IS NOT NULL")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM provider_profiles WHERE id='orphan' AND enabled=0")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM provider_profiles WHERE id='profile' AND name='Archive'")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM sync_peer_watermarks WHERE highest_seen_generation=7")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM sync_target_state WHERE key_generation_id='g' AND last_pushed_logical_digest IS NULL")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM sync_device_config WHERE device_id=?")?.exists([prior])?);
        assert!(tx.prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'archival'")?.exists([])?);
        assert!(!tx.prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'erased'")?.exists([])?);
        integrity(tx)
    }).await.unwrap();
}

#[tokio::test]
async fn merge_replay_and_replaced_histories_do_not_alias_source_revisions() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;
    memory(&a).await;
    assert_eq!(apply(&b, plain(&a).await).await.memory_items_restored, 5);
    assert_eq!(apply(&b, plain(&a).await).await.memory_items_restored, 0);
    a.execute_write(|tx| {
        tx.execute("UPDATE story_meta SET restore_generation=2", [])?;
        Ok(())
    })
    .await
    .unwrap();
    apply(&b, plain(&a).await).await;
    b.execute_read(|tx|{
        assert_eq!(count(tx,"memory_versions")?,5);
        assert_eq!(count(tx,"backup_restore_rev_maps")?,10);
        assert!(!tx.prepare("SELECT source_rev FROM backup_restore_rev_maps GROUP BY source_rev HAVING count(DISTINCT local_rev)<>2")?.exists([])?);
        assert_eq!(count(tx,"memory_generation_usages")?,1);
        assert!(tx.prepare("SELECT 1 FROM character_beliefs WHERE origin_fact_id='fact'")?.exists([])?);
        assert!(tx.prepare("SELECT 1 FROM memory_extraction_watermarks WHERE last_extracted_seq=1")?.exists([])?);
        integrity(tx)
    }).await.unwrap();
}

#[tokio::test]
async fn edited_or_purged_anchor_blocks_whole_key_spans_and_usages() {
    for op in [
        EventMutation::EditBody("local".into()),
        EventMutation::Purge,
    ] {
        let source = tempdir().unwrap();
        let dest = tempdir().unwrap();
        let (a, b) = (test_db(source.path()), test_db(dest.path()));
        seed(&a).await;
        apply(&b, plain(&a).await).await;
        memory(&a).await;
        b.execute_write(move|tx|{
            mutate_event(tx,&memory_core::MemoryMutationHook,"s",1,op)?;
            tx.execute_batch("INSERT INTO short_term_notes(id,story_id,kind,note_key,body,origin_seq,created_rev,created_at,updated_at)
                VALUES('local','s','goal','key','local',0,1,1,1);")?;
            Ok(())
        }).await.unwrap();
        apply(&b, plain(&a).await).await;
        b.execute_read(|tx| {
            assert_eq!(count(tx, "memory_extraction_spans")?, 0);
            assert_eq!(count(tx, "memory_generation_usages")?, 0);
            assert_eq!(count(tx, "memory_invalidations")?, 0);
            assert_eq!(count(tx, "world_facts")?, 0);
            assert_eq!(count(tx, "short_term_notes")?, 2);
            assert!(!tx
                .prepare("SELECT 1 FROM short_term_notes WHERE id IN ('before','after')")?
                .exists([])?);
            assert!(tx
                .prepare("SELECT 1 FROM character_beliefs WHERE origin_fact_id IS NULL")?
                .exists([])?);
            assert!(!tx
                .prepare("SELECT 1 FROM memory_extraction_watermarks WHERE last_extracted_seq>0")?
                .exists([])?);
            integrity(tx)
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn complete_archive_replays_domain_tables_and_restores_request_routes() {
    let (d1, d2, out) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(d1.path()), test_db(d2.path()));
    seed(&a).await;
    memory(&a).await;
    let child = dependencies(&a).await;
    let hash = sha(b"blob");
    blobs::stage(d1.path(), &hash, b"blob").unwrap();
    a.execute_write(move|tx|{
        tx.execute_batch("INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at)
          VALUES('l','lorebook','Book','a','{}','{}',1,2);
          INSERT INTO story_library_links VALUES('s',NULL,1,2);
          INSERT INTO story_lorebooks VALUES('s','l',1);
          INSERT INTO story_era_settings(story_id,updated_at) VALUES('s',2);
          INSERT INTO threads VALUES('legacy','s','scene','chat',1);
          INSERT INTO thread_events VALUES('s',1,'legacy','create','{}');
          INSERT INTO thread_prefs VALUES('s','legacy','{}');
          INSERT INTO story_threads VALUES('room','s','group:x','group','Room','[\"p\"]',0,1,2,NULL);
          INSERT INTO thread_read_states VALUES('s','room','p',1,2);
          INSERT INTO character_routines(id,precedence_key,story_id,person_id,start_minute,end_minute,status,updated_at)
          VALUES('routine','key','s','p',0,10,'free',1);
          INSERT INTO proactive_policies(story_id,updated_at) VALUES('s',1);
          INSERT INTO event_swipes VALUES('swipe','s',1,0,'archival phrase',1,1);
          UPDATE event SET uid='user:original';
          INSERT INTO read_annotations(id,story_id,viewer_id,event_seq,event_rev,kind,created_at,updated_at)
          VALUES('bookmark','s','p',1,1,'bookmark',1,2);
          INSERT INTO read_progress VALUES('s','p',1,0,2);
          INSERT INTO character_memories(id,story_id,owner_id,topic_key,summary,origin_seq,created_rev,created_at,updated_at)
          VALUES('cm','s','p','topic','summary',1,6,1,2);
          INSERT INTO world_fact_witnesses VALUES('fact','p');
          INSERT INTO memory_invalidations VALUES('short_term_note','before','s',6,1);
          INSERT INTO memory_extraction_span_invalidations VALUES('span','s',6,1);
          INSERT OR REPLACE INTO memory_extraction_watermarks VALUES('s','scene',0,0,2);
          INSERT INTO sync_branch_routes VALUES('peer','s',1,'user:original','s',1);
          INSERT INTO sync_merge_records(id,sync_run_id,kind,story_id,remote_device_id,created_at)
          VALUES('merge','run','entity_lww_resolved','s','peer',1);")?;
        tx.execute("INSERT INTO sync_request_routes VALUES(?,'user:original','s',1,1)",[child])?;
        tx.execute("INSERT INTO sync_blobs VALUES(?,'text/plain',4,1)",[hash])?;
        story_core::finalize_initial_event_hash(tx,"s",1)?;
        for table in TABLES{assert!(count(tx,table)?>0,"fixture missing {table}");}
        Ok(())
    }).await.unwrap();
    for pass in [None, Some("archive-pass")] {
        let file = out.path().join("all.scbackup");
        export(
            a.execute_read(snapshot).await.unwrap(),
            d1.path(),
            &file,
            pass,
        )
        .unwrap();
        for replacing in [false, false, true] {
            let archive = read(d2.path(), &file, pass).unwrap();
            archive.stage(d2.path()).unwrap();
            b.execute_control_write(move |tx| {
                let mut counts = vec![];
                for table in TABLES {
                    counts.push((table, count(&archive.source, table)?));
                }
                if replacing {
                    replace(tx, archive)?;
                } else {
                    merge(tx, archive)?;
                }
                for (table, n) in counts {
                    if *table != "memory_extraction_watermarks" || replacing {
                        assert_eq!(count(tx, table)?, n, "{table} replace={replacing}");
                    }
                }
                let original: String = tx.query_row(
                    "SELECT original_story_id FROM sync_request_routes",
                    [],
                    |r| r.get(0),
                )?;
                assert_eq!(
                    story_core::find_user_event_for_request(tx, &original, "original")?
                        .unwrap()
                        .0,
                    "s"
                );
                integrity(tx)
            })
            .await
            .unwrap();
        }
    }
}

#[tokio::test]
async fn missing_required_parent_excludes_entire_block_key_and_colliding_fact_id_is_remapped() {
    let (d1, d2) = (tempdir().unwrap(), tempdir().unwrap());
    let (a, b) = (test_db(d1.path()), test_db(d2.path()));
    seed(&a).await;
    apply(&b, plain(&a).await).await;
    memory(&a).await;
    dependencies(&a).await;
    a.execute_write(|tx|{
        tx.execute_batch("INSERT INTO arcs(id,lineage_id,story_id,tier,start_seq,end_seq,created_rev,start_date,end_date,title,created_at,updated_at)
            VALUES('lost','other','s',2,1,1,7,'date','date','losing',1,2);
            INSERT INTO arc_blocks(id,lineage_id,arc_id,arc_lineage_id,story_id,start_seq,end_seq,witness_key,created_rev,summary,created_at,updated_at)
            VALUES('new-block','bl','lost','al','s',1,1,'p',8,'superseding',1,3);
            UPDATE story_meta SET revision=8;")?;
        Ok(())
    }).await.unwrap();
    b.execute_write(|tx|{
        tx.execute_batch("INSERT INTO arcs(id,lineage_id,story_id,tier,start_seq,end_seq,created_rev,start_date,end_date,title,created_at,updated_at)
            VALUES('local','other','s',2,1,1,2,'date','date','local',1,9);
            INSERT INTO world_facts(id,story_id,kind,fact_key,title,origin_seq,created_rev,created_at,updated_at)
            VALUES('fact','s','place','different','Paris',1,3,1,3);
            UPDATE story_meta SET revision=3;")?;
        Ok(())
    }).await.unwrap();
    for _ in 0..2 {
        apply(&b, plain(&a).await).await;
    }
    b.execute_read(|tx|{
        assert_eq!(count(tx,"arc_blocks")?,0);
        assert_eq!(count(tx,"world_facts")?,2);
        assert!(tx.prepare("SELECT 1 FROM character_beliefs b JOIN world_facts f ON f.id=b.origin_fact_id WHERE f.id<>'fact' AND f.title='London'")?.exists([])?);
        integrity(tx)
    }).await.unwrap();
}

#[tokio::test]
async fn scbk_v2_streaming_round_trip_encryption_tamper_and_replace() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;
    memory(&a).await;

    let blob1 = vec![0xABu8; 256 * 1024];
    let blob2 = vec![0xCDu8; 300 * 1024];
    let h1 = sha(&blob1);
    let h2 = sha(&blob2);
    blobs::stage(source.path(), &h1, &blob1).unwrap();
    blobs::stage(source.path(), &h2, &blob2).unwrap();
    let (h1c, h2c, len1, len2) = (
        h1.clone(),
        h2.clone(),
        blob1.len() as i64,
        blob2.len() as i64,
    );
    a.execute_write(move |tx| {
        tx.execute(
            "INSERT INTO sync_blobs VALUES(?,'image/png',?,10)",
            params![h1c, len1],
        )?;
        tx.execute(
            "INSERT INTO sync_blobs VALUES(?,'image/png',?,11)",
            params![h2c, len2],
        )?;
        Ok(())
    })
    .await
    .unwrap();

    // 1) Plaintext SCBK v2 round-trip
    let plain_path = outside.path().join("stream-plain.scbackup");
    let exp_plain = export_v2(
        a.execute_read(snapshot).await.unwrap(),
        source.path(),
        &plain_path,
        None,
    )
    .unwrap();
    assert_eq!(exp_plain.manifest.format_version, 2);
    assert!(!exp_plain.manifest.encrypted);
    assert_eq!(exp_plain.manifest.blobs_count, 2);
    let raw_plain = std::fs::read(&plain_path).unwrap();
    assert_eq!(&raw_plain[..8], b"SCBK\x02\x00\x00\x00");
    assert_eq!(exp_plain.archive_sha256, sha(&raw_plain));

    let arch_plain = read(dest.path(), &plain_path, None).unwrap();
    assert_eq!(arch_plain.manifest.format_version, 2);
    arch_plain.stage(dest.path()).unwrap();
    assert_eq!(blobs::read(dest.path(), &h1).unwrap(), blob1);
    assert_eq!(blobs::read(dest.path(), &h2).unwrap(), blob2);

    // 2) Encrypted SCBK v2 round-trip + tamper checks + replace restore
    let enc_path = outside.path().join("stream-enc.scbackup");
    let pass = Some("streaming-v2-secret");
    let exp_enc = export_v2(
        a.execute_read(snapshot).await.unwrap(),
        source.path(),
        &enc_path,
        pass,
    )
    .unwrap();
    assert_eq!(exp_enc.manifest.format_version, 2);
    assert!(exp_enc.manifest.encrypted);
    let raw_enc = std::fs::read(&enc_path).unwrap();
    assert_eq!(&raw_enc[..8], b"SCBK\x02\x00\x01\x00");
    assert!(!String::from_utf8_lossy(&raw_enc).contains("archival phrase"));
    assert_eq!(exp_enc.archive_sha256, sha(&raw_enc));

    // Missing / wrong passphrase errors preserved
    assert_eq!(
        read(dest.path(), &enc_path, None).err().unwrap().code(),
        "BACKUP_PASSPHRASE_REQUIRED"
    );
    assert_eq!(
        read(dest.path(), &enc_path, Some("wrong-pass"))
            .err()
            .unwrap()
            .code(),
        "SYNC_PASSPHRASE_MISMATCH"
    );

    // Trailing byte rejection
    let trail_path = outside.path().join("trail.scbackup");
    let mut trail = raw_enc.clone();
    trail.push(0);
    std::fs::write(&trail_path, &trail).unwrap();
    assert!(read(dest.path(), &trail_path, pass).is_err());

    // Mid-payload flip rejection
    let flip_path = outside.path().join("flip.scbackup");
    let mut flipped = raw_enc.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 0x40;
    std::fs::write(&flip_path, &flipped).unwrap();
    assert!(read(dest.path(), &flip_path, pass).is_err());

    // Truncated EOF rejection
    let trunc_path = outside.path().join("trunc.scbackup");
    std::fs::write(&trunc_path, &raw_enc[..raw_enc.len() - 10]).unwrap();
    assert!(read(dest.path(), &trunc_path, pass).is_err());

    // Full encrypted replace restore into fresh DB b
    let arch_enc = read(dest.path(), &enc_path, pass).unwrap();
    let dest2 = tempdir().unwrap();
    arch_enc.stage(dest2.path()).unwrap();
    assert_eq!(blobs::read(dest2.path(), &h1).unwrap(), blob1);
    assert_eq!(blobs::read(dest2.path(), &h2).unwrap(), blob2);
    let restored = b
        .execute_write(move |tx| replace(tx, arch_enc))
        .await
        .unwrap();
    assert_eq!(restored.blobs_restored, 2);
    assert_eq!(restored.events_restored, 1);
    assert_eq!(restored.people_restored, 1);
}

#[tokio::test]
async fn scbk_v2_enforces_symmetric_36mib_line_cap_and_round_trips_large_library_item() {
    let source = tempdir().unwrap();
    let dest = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let (a, b) = (test_db(source.path()), test_db(dest.path()));
    seed(&a).await;

    // 1) Valid large library item (> 8 MiB old cap, <= 36 MiB new cap: ~12 MiB row) round-trips cleanly
    let chunk_6m = format!("{{\"payload\":\"{}\"}}", "x".repeat(6 * 1024 * 1024));
    let c1 = chunk_6m.clone();
    let c2 = chunk_6m.clone();
    a.execute_write(move |tx| {
        tx.execute(
            "INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at)
             VALUES('large-ok','lorebook','LargeLore','a',?,?,1,2)",
            params![c1, c2],
        )?;
        Ok(())
    })
    .await
    .unwrap();

    let v2_path = outside.path().join("large-valid.scbackup");
    let snap_valid = a.execute_read(snapshot).await.unwrap();
    assert!(snap_valid.jsonl.len() > 12 * 1024 * 1024);
    let exp = export_v2(snap_valid, source.path(), &v2_path, None).unwrap();
    assert_eq!(exp.manifest.format_version, 2);
    assert_eq!(exp.manifest.library_items_count, 1);

    let arch = read(dest.path(), &v2_path, None).unwrap();
    let restored = b.execute_write(move |tx| replace(tx, arch)).await.unwrap();
    assert_eq!(restored.library_items_restored, 1);

    // 2) Oversized row (> 36 MiB V2_MAX_LINE_BYTES) is rejected in snapshot/append_line BEFORE export/publish
    let over_19m = format!("{{\"payload\":\"{}\"}}", "y".repeat(19 * 1024 * 1024));
    let o1 = over_19m.clone();
    let o2 = over_19m;
    a.execute_write(move |tx| {
        tx.execute(
            "INSERT INTO library_items(id,kind,name,order_key,data_json,raw_json,created_at,updated_at)
             VALUES('too-big','lorebook','TooBig','b',?,?,1,2)",
            params![o1, o2],
        )?;
        Ok(())
    })
    .await
    .unwrap();
    let err = a.execute_read(snapshot).await.err().unwrap();
    assert_eq!(err.code(), "BACKUP_INVALID");
}

fn build_raw_v2_archive(manifest: &BackupArchiveManifestV1, records: &[(u8, &[u8])]) -> Vec<u8> {
    let manifest_json = serde_json::to_vec(manifest).unwrap();
    let mut payload = Vec::new();
    for (kind, plain) in records {
        payload.push(*kind);
        payload.extend_from_slice(&(plain.len() as u32).to_le_bytes());
        payload.extend_from_slice(plain);
    }
    let mut out = Vec::with_capacity(20 + manifest_json.len() + payload.len());
    out.extend_from_slice(b"SCBK\x02\x00");
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(manifest_json.len() as u32).to_le_bytes());
    out.extend_from_slice(&manifest_json);
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

#[tokio::test]
async fn scbk_v2_decode_enforces_manifest_caps_empty_jsonl_and_incremental_blob_bounds() {
    let source = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let a = test_db(source.path());
    seed(&a).await;

    let base_snap = a.execute_read(snapshot).await.unwrap();
    let mut base_manifest = base_snap.manifest.clone();
    base_manifest.format_version = 2;
    base_manifest.payload_sha256 = v2_payload_digest(&sha(&base_snap.jsonl), &base_snap.blobs);

    // (a) Manifest blobs_count > 100_000 rejected immediately BEFORE reading any payload record
    let mut over_count_manifest = base_manifest.clone();
    over_count_manifest.blobs_count = 100_001;
    let over_count_bytes = build_raw_v2_archive(
        &over_count_manifest,
        &[(V2_REC_JSONL, &base_snap.jsonl), (V2_REC_EOF, &[])],
    );
    let over_count_path = outside.path().join("over-blobs-count.scbackup");
    std::fs::write(&over_count_path, &over_count_bytes).unwrap();
    assert_eq!(
        read(source.path(), &over_count_path, None)
            .err()
            .unwrap()
            .code(),
        "BACKUP_INVALID"
    );

    // (b) Empty V2_REC_JSONL chunk rejected
    let empty_jsonl_bytes = build_raw_v2_archive(
        &base_manifest,
        &[
            (V2_REC_JSONL, &[]),
            (V2_REC_JSONL, &base_snap.jsonl),
            (V2_REC_EOF, &[]),
        ],
    );
    let empty_jsonl_path = outside.path().join("empty-jsonl-chunk.scbackup");
    std::fs::write(&empty_jsonl_path, &empty_jsonl_bytes).unwrap();
    assert_eq!(
        read(source.path(), &empty_jsonl_path, None)
            .err()
            .unwrap()
            .code(),
        "BACKUP_INVALID"
    );

    // (c) Extra V2_REC_BLOB exceeding manifest.blobs_count (0 -> 1 and 1 -> 2) rejected incrementally
    let extra_blob_raw = b"unexpected-blob";
    let extra_hash = sha(extra_blob_raw);
    let mut blob_rec = Vec::with_capacity(64 + extra_blob_raw.len());
    blob_rec.extend_from_slice(extra_hash.as_bytes());
    blob_rec.extend_from_slice(extra_blob_raw);
    let extra_blob_bytes = build_raw_v2_archive(
        &base_manifest,
        &[
            (V2_REC_JSONL, &base_snap.jsonl),
            (V2_REC_BLOB, &blob_rec),
            (V2_REC_EOF, &[]),
        ],
    );
    let extra_blob_path = outside.path().join("extra-blob.scbackup");
    std::fs::write(&extra_blob_path, &extra_blob_bytes).unwrap();
    assert_eq!(
        read(source.path(), &extra_blob_path, None)
            .err()
            .unwrap()
            .code(),
        "BACKUP_INVALID"
    );

    let second_blob_raw = b"second-unexpected-blob";
    let second_hash = sha(second_blob_raw);
    let mut second_blob_rec = Vec::with_capacity(64 + second_blob_raw.len());
    second_blob_rec.extend_from_slice(second_hash.as_bytes());
    second_blob_rec.extend_from_slice(second_blob_raw);
    let mut one_blob_manifest = base_manifest.clone();
    one_blob_manifest.blobs_count = 1;
    let two_blobs_bytes = build_raw_v2_archive(
        &one_blob_manifest,
        &[
            (V2_REC_JSONL, &base_snap.jsonl),
            (V2_REC_BLOB, &blob_rec),
            (V2_REC_BLOB, &second_blob_rec),
            (V2_REC_EOF, &[]),
        ],
    );
    let two_blobs_path = outside.path().join("two-blobs-when-one.scbackup");
    std::fs::write(&two_blobs_path, &two_blobs_bytes).unwrap();
    assert_eq!(
        read(source.path(), &two_blobs_path, None)
            .err()
            .unwrap()
            .code(),
        "BACKUP_INVALID"
    );

    // (d) decode_v2 also enforces V2_MAX_LINE_BYTES (36 MiB) across chunked JSONL records
    let ten_mib_no_newline = vec![b'a'; 10 * 1024 * 1024];
    let over_line_bytes = build_raw_v2_archive(
        &base_manifest,
        &[
            (V2_REC_JSONL, &ten_mib_no_newline),
            (V2_REC_JSONL, &ten_mib_no_newline),
            (V2_REC_JSONL, &ten_mib_no_newline),
            (V2_REC_JSONL, &ten_mib_no_newline),
            (V2_REC_EOF, &[]),
        ],
    );
    let over_line_path = outside.path().join("over-line-36m.scbackup");
    std::fs::write(&over_line_path, &over_line_bytes).unwrap();
    assert_eq!(
        read(source.path(), &over_line_path, None)
            .err()
            .unwrap()
            .code(),
        "BACKUP_INVALID"
    );
}

#[tokio::test]
async fn exact_v1_wire_len_matches_export_v1_byte_for_byte_and_switches_at_exact_128mib() {
    let source = tempdir().unwrap();
    let outside = tempdir().unwrap();
    let a = test_db(source.path());
    seed(&a).await;

    // Cover all mod-3 Base64 padding remainders (0, 1, 2) across multiple blobs
    for (idx, payload) in [
        b"".as_slice(),
        b"a".as_slice(),
        b"ab".as_slice(),
        b"abc".as_slice(),
        &[0x5Au8; 1025],
    ]
    .into_iter()
    .enumerate()
    {
        let h = sha(payload);
        blobs::stage(source.path(), &h, payload).unwrap();
        let len = payload.len() as i64;
        let ts = idx as i64 + 1;
        a.execute_write(move |tx| {
            tx.execute(
                "INSERT INTO sync_blobs VALUES(?,'application/octet-stream',?,?)",
                params![h, len, ts],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    }

    // 1) Byte-for-byte accuracy for both plaintext and encrypted v1 archives with blobs
    for (label, pass) in [("plain", None), ("enc", Some("exact-wire-pass"))] {
        let snap = a.execute_read(snapshot).await.unwrap();
        let predicted = exact_v1_wire_len(&snap, pass.is_some()).unwrap();
        let p = outside.path().join(format!("exact-{label}.scbackup"));
        let out = export_v1(snap, source.path(), &p, pass).unwrap();
        let disk_len = std::fs::metadata(&p).unwrap().len();
        assert_eq!(
            predicted, out.byte_len,
            "predicted != out.byte_len ({label})"
        );
        assert_eq!(predicted, disk_len, "predicted != disk_len ({label})");
    }

    // 2) Boundary selection tests:
    //    - JSONL of (128 MiB - 4096) with 0 blobs -> fits <= 128 MiB -> selects SCBK v1
    //    - JSONL of 128 MiB -> total > 128 MiB -> selects SCBK v2
    //    - Exact wire total == 128 MiB -> selects SCBK v1; exact wire total == 128 MiB + 1 -> selects SCBK v2
    let clean_dir = tempdir().unwrap();
    let clean_db = test_db(clean_dir.path());
    seed(&clean_db).await;
    let base = clean_db.execute_read(snapshot).await.unwrap();
    let base_overhead = exact_v1_wire_len(&base, false).unwrap() as usize - base.jsonl.len();

    let make_padded_snapshot = |target_jsonl_len: usize| -> Snapshot {
        assert!(target_jsonl_len > base.jsonl.len() + 64);
        let mut jsonl = base.jsonl.clone();
        // Append valid `read_progress` or comment-free JSONL padding? `export` passes `jsonl`
        // verbatim without re-parsing; let's pad an existing valid event body row so the archive
        // is even structurally valid if needed, or pad `jsonl` buffer to exact length for `export`!
        let extra = target_jsonl_len - jsonl.len();
        jsonl.extend(std::iter::repeat_n(b' ', extra - 1));
        jsonl.push(b'\n');
        Snapshot {
            manifest: base.manifest.clone(),
            jsonl,
            blobs: BTreeMap::new(),
        }
    };

    // (i) 128 MiB - 4096 JSONL -> selects v1
    let near_path = outside.path().join("near-128m.scbackup");
    let near_out = export(
        make_padded_snapshot(MAX_BACKUP_FILE_BYTES - 4096),
        clean_dir.path(),
        &near_path,
        None,
    )
    .unwrap();
    assert_eq!(near_out.manifest.format_version, 1);

    // (ii) 128 MiB JSONL -> selects v2
    let at_128m_jsonl_path = outside.path().join("jsonl-128m.scbackup");
    let at_128m_jsonl_out = export(
        make_padded_snapshot(MAX_BACKUP_FILE_BYTES),
        clean_dir.path(),
        &at_128m_jsonl_path,
        None,
    )
    .unwrap();
    assert_eq!(at_128m_jsonl_out.manifest.format_version, 2);

    // (iii) Exact wire total == MAX_BACKUP_FILE_BYTES (128 MiB) -> selects v1
    let exact_128m_wire_jsonl = MAX_BACKUP_FILE_BYTES - base_overhead;
    let exact_fit_snap = make_padded_snapshot(exact_128m_wire_jsonl);
    assert_eq!(
        exact_v1_wire_len(&exact_fit_snap, false).unwrap(),
        MAX_BACKUP_FILE_BYTES as u64
    );
    let exact_fit_path = outside.path().join("exact-fit-128m.scbackup");
    let exact_fit_out = export(exact_fit_snap, clean_dir.path(), &exact_fit_path, None).unwrap();
    assert_eq!(exact_fit_out.manifest.format_version, 1);
    assert_eq!(exact_fit_out.byte_len, MAX_BACKUP_FILE_BYTES as u64);

    // (iv) Exact wire total == MAX_BACKUP_FILE_BYTES + 1 -> selects v2
    let plus_one_snap = make_padded_snapshot(exact_128m_wire_jsonl + 1);
    assert_eq!(
        exact_v1_wire_len(&plus_one_snap, false).unwrap(),
        MAX_BACKUP_FILE_BYTES as u64 + 1
    );
    let plus_one_path = outside.path().join("plus-one-128m.scbackup");
    let plus_one_out = export(plus_one_snap, clean_dir.path(), &plus_one_path, None).unwrap();
    assert_eq!(plus_one_out.manifest.format_version, 2);
}

#[tokio::test]
async fn a_lost_picture_does_not_keep_the_rest_from_being_saved() {
    let (home, out) = (tempdir().unwrap(), tempdir().unwrap());
    let db = test_db(home.path());
    seed(&db).await;
    let mut hashes = vec![];
    for bytes in [b"kept".as_slice(), b"gone", b"cut short"] {
        let blob = Blob::stage(home.path(), "image/png", bytes).unwrap();
        hashes.push(blob.sha256.clone());
        db.execute_write(move |tx| blob.register(tx)).await.unwrap();
    }
    let blobs = home.path().join("blobs");
    std::fs::remove_file(blobs.join(&hashes[1])).unwrap();
    std::fs::write(blobs.join(&hashes[2]), b"cut").unwrap();

    let dir = home.path().to_owned();
    let (snapshot, missing) = db
        .execute_read(move |tx| {
            let missing = missing_blobs(tx, &dir)?;
            Ok((snapshot_without(tx, &missing)?, missing))
        })
        .await
        .unwrap();
    assert_eq!(missing, hashes[1..].iter().cloned().collect());
    let path = out.path().join("a.scbackup");
    export(snapshot, home.path(), &path, Some("pass")).unwrap();

    let there = tempdir().unwrap();
    let other = test_db(there.path());
    let archive = read(there.path(), &path, Some("pass")).unwrap();
    assert_eq!(
        (archive.manifest.blobs_count, archive.manifest.events_count),
        (1, 1)
    );
    archive.stage(there.path()).unwrap();
    apply(&other, archive).await;
    assert!(blobs::has_verified(there.path(), &hashes[0], 4));
}
