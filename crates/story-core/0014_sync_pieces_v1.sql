-- What this device put on the remote, and the version it got there. A piece is named by its content.
CREATE TABLE sync_remote_pieces (
    target_key TEXT NOT NULL CHECK (length(trim(target_key)) > 0),
    key_generation_id TEXT NOT NULL CHECK (length(trim(key_generation_id)) > 0),
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    remote_version_tag TEXT NOT NULL CHECK (length(trim(remote_version_tag)) > 0),
    PRIMARY KEY (target_key, key_generation_id, sha256)
) WITHOUT ROWID;
-- Histories of entries now travel with the entries.
DELETE FROM sync_blobs WHERE mime_type = 'application/x-sandcastle-ancestry-chunk+json';
