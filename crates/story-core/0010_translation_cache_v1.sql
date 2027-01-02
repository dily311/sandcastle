-- A cache: never synced or backed up, and safe to empty.
CREATE TABLE translations (
    source_sha256 TEXT NOT NULL CHECK (length(source_sha256) = 64),
    language TEXT NOT NULL CHECK (length(trim(language)) > 0),
    body TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (source_sha256, language)
) WITHOUT ROWID;
CREATE INDEX idx_translations_age ON translations(created_at);
