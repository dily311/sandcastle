CREATE TABLE provider_profile (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    provider TEXT NOT NULL,
    base_url TEXT,
    model TEXT NOT NULL,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    meta TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta) AND json_type(meta) = 'object')
);

CREATE UNIQUE INDEX one_default_provider_profile ON provider_profile(is_default) WHERE is_default = 1;

CREATE TABLE plugin (
    id TEXT PRIMARY KEY NOT NULL CHECK (id IN ('phone', 'memory', 'schedule')),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1))
);

INSERT INTO plugin(id) VALUES ('phone'), ('memory'), ('schedule');
