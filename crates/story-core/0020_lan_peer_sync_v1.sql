-- Rebuild sync_device_config to allow 'lan_peer' target_kind and store stable LAN peer metadata.
CREATE TABLE sync_device_config_v20 (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device_id TEXT NOT NULL CHECK (length(trim(device_id)) > 0),
    config_generation INTEGER NOT NULL DEFAULT 1 CHECK (config_generation >= 1),
    target_kind TEXT NOT NULL DEFAULT 'none' CHECK (target_kind IN ('none', 'folder', 'google_drive', 'lan_peer')),
    folder_path TEXT,
    drive_client_id TEXT,
    drive_account_hint TEXT,
    lan_peer_id TEXT,
    lan_target_key TEXT,
    -- Bare UUIDv4 references ONLY (required by PlatformSecretStore::token Uuid::parse_str).
    passphrase_secret_ref TEXT,
    drive_token_secret_ref TEXT,
    last_sync_at_ms INTEGER,
    last_sync_status TEXT NOT NULL DEFAULT 'idle' CHECK (last_sync_status IN ('idle', 'ok', 'conflict_forked', 'failed')),
    last_sync_error TEXT,
    updated_at INTEGER NOT NULL,
    CHECK (target_kind != 'folder' OR (folder_path IS NOT NULL AND length(trim(folder_path)) > 0)),
    CHECK (target_kind != 'lan_peer' OR (lan_peer_id IS NOT NULL AND length(trim(lan_peer_id)) > 0 AND lan_target_key IS NOT NULL AND length(trim(lan_target_key)) > 0))
);
INSERT INTO sync_device_config_v20(
    id, device_id, config_generation, target_kind, folder_path, drive_client_id, drive_account_hint,
    lan_peer_id, lan_target_key, passphrase_secret_ref, drive_token_secret_ref,
    last_sync_at_ms, last_sync_status, last_sync_error, updated_at
)
SELECT
    id, device_id, config_generation, target_kind, folder_path, drive_client_id, drive_account_hint,
    NULL, NULL, passphrase_secret_ref, drive_token_secret_ref,
    last_sync_at_ms, last_sync_status, last_sync_error, updated_at
FROM sync_device_config;
DROP TABLE sync_device_config;
ALTER TABLE sync_device_config_v20 RENAME TO sync_device_config;
