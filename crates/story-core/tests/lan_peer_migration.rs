use std::time::Duration;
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

async fn verify_upgrade_preserving_sync_row(from_version: usize, mode: &str) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("story.db");
    let open = |n: usize| {
        StoryDbActor::open_file(
            db_path.clone(),
            all_migrations().into_iter().take(n).collect(),
        )
        .unwrap()
    };

    let old = open(from_version);
    let pass_ref = new_id();
    let drive_ref = new_id();
    let mode_owned = mode.to_owned();
    let pass_ref_w = pass_ref.clone();
    let drive_ref_w = drive_ref.clone();
    let original_device_id: String = old
        .execute_write(move |tx| {
            let device_id: String = tx.query_row(
                "SELECT device_id FROM sync_device_config WHERE id = 1",
                [],
                |r| r.get(0),
            )?;
            if mode_owned == "folder" {
                tx.execute(
                    "UPDATE sync_device_config
                     SET config_generation = 4, target_kind = 'folder', folder_path = 'D:\\Sync\\Sandcastle',
                         drive_client_id = NULL, drive_account_hint = NULL,
                         passphrase_secret_ref = ?1, drive_token_secret_ref = NULL,
                         last_sync_at_ms = 1234567, last_sync_status = 'ok', last_sync_error = NULL,
                         updated_at = 7654321
                     WHERE id = 1",
                    [&pass_ref_w],
                )?;
            } else {
                tx.execute(
                    "UPDATE sync_device_config
                     SET config_generation = 7, target_kind = 'google_drive', folder_path = NULL,
                         drive_client_id = 'client-123.apps.googleusercontent.com',
                         drive_account_hint = 'user@example.com',
                         passphrase_secret_ref = ?1, drive_token_secret_ref = ?2,
                         last_sync_at_ms = 9999999, last_sync_status = 'conflict_forked',
                         last_sync_error = NULL, updated_at = 8888888
                     WHERE id = 1",
                    [&pass_ref_w, &drive_ref_w],
                )?;
            }
            Ok(device_id)
        })
        .await
        .unwrap();
    assert!(old.drain_and_close(Duration::from_secs(5)).await);

    let upgraded = open(20);
    let mode_owned = mode.to_owned();
    upgraded
        .execute_write(move |tx| {
            let ver: i64 = tx.query_row("SELECT schema_version FROM story_meta WHERE id = 1", [], |r| {
                r.get(0)
            })?;
            assert_eq!(ver, 20);
            assert!(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?);
            assert_eq!(
                tx.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))?,
                1
            );
            assert_eq!(
                tx.query_row("PRAGMA legacy_alter_table", [], |r| r.get::<_, i64>(0))?,
                0
            );

            let row = tx.query_row(
                "SELECT device_id, config_generation, target_kind, folder_path, drive_client_id,
                        drive_account_hint, lan_peer_id, lan_target_key, passphrase_secret_ref,
                        drive_token_secret_ref, last_sync_at_ms, last_sync_status, last_sync_error, updated_at
                 FROM sync_device_config WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<i64>>(10)?,
                        r.get::<_, String>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, i64>(13)?,
                    ))
                },
            )?;
            assert_eq!(row.0, original_device_id);
            assert_eq!(row.6, None);
            assert_eq!(row.7, None);
            assert_eq!(row.8.as_deref(), Some(pass_ref.as_str()));
            if mode_owned == "folder" {
                assert_eq!(row.1, 4);
                assert_eq!(row.2, "folder");
                assert_eq!(row.3.as_deref(), Some("D:\\Sync\\Sandcastle"));
                assert_eq!(row.4, None);
                assert_eq!(row.5, None);
                assert_eq!(row.9, None);
                assert_eq!(row.10, Some(1234567));
                assert_eq!(row.11, "ok");
                assert_eq!(row.13, 7654321);
            } else {
                assert_eq!(row.1, 7);
                assert_eq!(row.2, "google_drive");
                assert_eq!(row.3, None);
                assert_eq!(
                    row.4.as_deref(),
                    Some("client-123.apps.googleusercontent.com")
                );
                assert_eq!(row.5.as_deref(), Some("user@example.com"));
                assert_eq!(row.9.as_deref(), Some(drive_ref.as_str()));
                assert_eq!(row.10, Some(9999999));
                assert_eq!(row.11, "conflict_forked");
                assert_eq!(row.13, 8888888);
            }

            // CHECK constraint rejects lan_peer without both non-empty lan_peer_id and lan_target_key.
            assert!(tx
                .execute(
                    "UPDATE sync_device_config SET target_kind = 'lan_peer', lan_peer_id = NULL, lan_target_key = NULL WHERE id = 1",
                    [],
                )
                .is_err());
            assert!(tx
                .execute(
                    "UPDATE sync_device_config SET target_kind = 'lan_peer', lan_peer_id = '   ', lan_target_key = 'lan_peer:abc' WHERE id = 1",
                    [],
                )
                .is_err());
            assert!(tx
                .execute(
                    "UPDATE sync_device_config SET target_kind = 'lan_peer', lan_peer_id = 'host-1', lan_target_key = '' WHERE id = 1",
                    [],
                )
                .is_err());
            // Valid lan_peer row succeeds while keeping prior columns intact.
            tx.execute(
                "UPDATE sync_device_config SET target_kind = 'lan_peer', lan_peer_id = 'host-1', lan_target_key = 'lan_peer:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef' WHERE id = 1",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert!(upgraded.drain_and_close(Duration::from_secs(5)).await);
}

#[tokio::test]
async fn upgrade_v18_to_v20_preserves_folder_and_google_drive_rows() {
    verify_upgrade_preserving_sync_row(18, "folder").await;
    verify_upgrade_preserving_sync_row(18, "google_drive").await;
}

#[tokio::test]
async fn upgrade_v19_to_v20_preserves_folder_and_google_drive_rows() {
    verify_upgrade_preserving_sync_row(19, "folder").await;
    verify_upgrade_preserving_sync_row(19, "google_drive").await;
}
