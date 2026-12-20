CREATE TABLE provider_profiles (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    provider_kind TEXT NOT NULL CHECK (provider_kind IN ('openai', 'claude', 'gemini', 'vertex', 'novelai', 'fake')),
    base_url TEXT NOT NULL DEFAULT '',
    default_model TEXT NOT NULL CHECK (length(trim(default_model)) > 0),
    secret_ref TEXT,
    max_context_tokens INTEGER NOT NULL CHECK (max_context_tokens > 0),
    max_output_tokens INTEGER NOT NULL CHECK (max_output_tokens > 0 AND max_output_tokens < max_context_tokens),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE budget_policy (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    auto_paid_enabled INTEGER NOT NULL DEFAULT 0 CHECK (auto_paid_enabled IN (0, 1)),
    daily_limit_microusd INTEGER CHECK (daily_limit_microusd IS NULL OR daily_limit_microusd >= 0),
    monthly_limit_microusd INTEGER CHECK (monthly_limit_microusd IS NULL OR monthly_limit_microusd >= 0),
    updated_at INTEGER NOT NULL
);

CREATE TABLE budget_ledger (
    id TEXT PRIMARY KEY NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    profile_id TEXT NOT NULL REFERENCES provider_profiles(id),
    call_kind TEXT NOT NULL CHECK (call_kind IN ('main_generate', 'memory_extract', 'memory_compress', 'proactive_contact', 'utility')),
    status TEXT NOT NULL CHECK (status IN ('reserved', 'settled', 'released', 'unresolved')),
    estimated_microusd INTEGER NOT NULL CHECK (estimated_microusd >= 0),
    settled_microusd INTEGER CHECK (settled_microusd IS NULL OR settled_microusd >= 0),
    input_tokens INTEGER,
    output_tokens INTEGER,
    cached_tokens INTEGER,
    cache_write_tokens INTEGER,
    created_at INTEGER NOT NULL,
    settled_at INTEGER
);

CREATE TABLE cache_diagnostics (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    epoch INTEGER NOT NULL CHECK (epoch >= 1),
    prefix_hash TEXT NOT NULL,
    prefix_tokens INTEGER NOT NULL,
    dynamic_tokens INTEGER NOT NULL,
    actual_cached_tokens INTEGER,
    cache_write_tokens INTEGER,
    break_reason TEXT,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_ledger_window ON budget_ledger(created_at, status);
INSERT INTO budget_policy(id, updated_at) VALUES(1, 0);
