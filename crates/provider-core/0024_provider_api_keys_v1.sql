CREATE TABLE provider_api_keys (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    profile_id TEXT NOT NULL REFERENCES provider_profiles(id) ON DELETE CASCADE,
    label TEXT NOT NULL DEFAULT '',
    secret_ref TEXT NOT NULL CHECK (length(trim(secret_ref)) > 0),
    secret_bound_target TEXT NOT NULL CHECK (length(trim(secret_bound_target)) > 0),
    is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX idx_provider_api_keys_one_active
    ON provider_api_keys(profile_id)
    WHERE is_active = 1;

CREATE INDEX idx_provider_api_keys_profile_order
    ON provider_api_keys(profile_id, sort_order, created_at, id);

INSERT INTO provider_api_keys(
    id,
    profile_id,
    label,
    secret_ref,
    secret_bound_target,
    is_active,
    sort_order,
    created_at,
    updated_at
)
SELECT
    id,
    id,
    '',
    secret_ref,
    secret_bound_target,
    1,
    0,
    created_at,
    updated_at
FROM provider_profiles
WHERE secret_ref IS NOT NULL
  AND secret_bound_target IS NOT NULL
  AND length(trim(secret_ref)) > 0
  AND length(trim(secret_bound_target)) > 0;
