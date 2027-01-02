use story_core::*;

fn all_migrations() -> Vec<SchemaMigration> {
    let part = |id, name, sql| SchemaMigration {
        needs_fk_rebuild: false,
        id,
        name,
        sql,
    };
    vec![
        STORY_MIGRATION,
        part(
            2,
            "0002_memory_v1",
            include_str!("../../memory-core/0002_memory_v1.sql"),
        ),
        part(
            3,
            "0003_provider_meta_v1",
            include_str!("../../provider-core/0003_provider_meta_v1.sql"),
        ),
        GENERATION_MIGRATION,
        LIBRARY_MIGRATION,
        MEMORY_OPS_MIGRATION,
        SURFACES_MIGRATION,
        SYNC_BACKUP_MIGRATION,
        LIBRARY_KINDS_MIGRATION,
        TRANSLATION_CACHE_MIGRATION,
        STORY_CARDS_MIGRATION,
        part(
            12,
            "0012_model_prices_v1",
            include_str!("../../provider-core/0012_model_prices_v1.sql"),
        ),
        THEMES_MIGRATION,
        SYNC_PIECES_MIGRATION,
        EVENT_LOOKUP_MIGRATION,
        HELD_DRAFT_META_MIGRATION,
        AUTO_EXTRACT_FAILURES_MIGRATION,
        WRITINGS_MIGRATION,
        USER_SCRIPTS_MIGRATION,
        LAN_PEER_SYNC_MIGRATION,
    ]
}

#[tokio::test]
async fn solo_preview_revalidates_and_trashes_only_unambiguous_roots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("story.db"), all_migrations())?;
    db.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES
             ('me','Me','persona',0,0),('target','Target','character',0,0),('other','Other','character',0,0);
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at,meta_json) VALUES
             ('solo','Solo','me',0,0,0,'{}'),('shared','Shared','me',0,0,0,'{}'),
             ('daily','Daily','me',0,0,0,'{\"daily\":true}'),('from-phone','Phone','me',0,0,0,'{\"fromDaily\":true}'),
             ('host','Host','me',0,0,0,'{\"hostId\":\"target\"}'),('parent','Parent','me',0,0,0,'{}'),
             ('history','History','me',0,0,0,'{}'),('room','Room','me',0,0,0,'{}');
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at,parent_id,fork_seq,fork_revision)
             VALUES('branch','Branch','me',0,0,0,'parent',1,1);
             INSERT INTO story_cast(story_id,person_id,added_at) SELECT id,'target',0 FROM story;
             INSERT INTO story_cast(story_id,person_id,added_at) VALUES('shared','other',0),('solo','me',0);
             INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,actor_id,actor_name,body)
             VALUES('history',1,'event-history',0,0,'scene','assistant','other','Other','past participant');
             INSERT INTO story_threads(id,story_id,channel,surface_kind,title,participant_ids_json,created_at,updated_at)
             VALUES('room-thread','room','dm:other','dm','Other','[\"me\",\"other\"]',0,0);"
        )?;
        assert_eq!(solo_story_ids(tx, "target")?, vec!["solo"]);
        Ok(())
    }).await?;
    db.execute_write(|tx| {
        tx.execute(
            "INSERT INTO story_cast(story_id,person_id,added_at) VALUES('solo','other',0)",
            [],
        )?;
        Ok(())
    })
    .await?;
    let stale = db
        .execute_write(|tx| trash_person_with_solo_stories(tx, "target", &["solo".into()]))
        .await;
    assert!(matches!(
        stale,
        Err(StoryCoreError::Domain("SOLO_STORIES_CHANGED"))
    ));
    db.execute_read(|tx| {
        assert_eq!(person(tx, "target")?.deleted_at_ms, None);
        assert_eq!(story(tx, "solo")?.deleted_at_ms, None);
        Ok(())
    })
    .await?;
    db.execute_write(|tx| {
        tx.execute(
            "DELETE FROM story_cast WHERE story_id='solo' AND person_id='other'",
            [],
        )?;
        tx.execute_batch("CREATE TRIGGER synthetic_fail_person_delete BEFORE UPDATE OF deleted_at ON person WHEN NEW.id='target' BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;")?;
        Ok(())
    }).await?;
    assert!(db
        .execute_write(|tx| trash_person_with_solo_stories(tx, "target", &["solo".into()]))
        .await
        .is_err());
    db.execute_read(|tx| {
        assert_eq!(person(tx, "target")?.deleted_at_ms, None);
        assert_eq!(story(tx, "solo")?.deleted_at_ms, None);
        Ok(())
    })
    .await?;
    db.execute_write(|tx| {
        tx.execute_batch("DROP TRIGGER synthetic_fail_person_delete")?;
        trash_person_with_solo_stories(tx, "target", &["solo".into()])?;
        Ok(())
    })
    .await?;
    db.execute_read(|tx| {
        assert!(person(tx, "target").is_err());
        let deleted = list_stories(tx, true)?;
        assert_eq!(
            deleted
                .iter()
                .filter(|s| s.deleted_at_ms.is_some())
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            vec!["solo"]
        );
        Ok(())
    })
    .await?;
    db.execute_write(|tx| {
        restore_trash(tx, "person", "target")?;
        restore_trash(tx, "story", "solo")?;
        assert_eq!(person(tx, "target")?.deleted_at_ms, None);
        assert_eq!(story(tx, "solo")?.deleted_at_ms, None);
        Ok(())
    })
    .await?;
    Ok(())
}
