CREATE TABLE usage (
    request_id TEXT PRIMARY KEY NOT NULL,
    at INTEGER NOT NULL DEFAULT (unixepoch()),
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    input_tokens INTEGER NOT NULL CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK (output_tokens >= 0),
    cache_read_tokens INTEGER NOT NULL CHECK (cache_read_tokens >= 0),
    cache_write_tokens INTEGER NOT NULL CHECK (cache_write_tokens >= 0),
    cost_usd REAL CHECK (cost_usd >= 0),
    estimated INTEGER NOT NULL CHECK (estimated IN (0, 1)),
    purpose TEXT NOT NULL
);

CREATE INDEX usage_by_time ON usage(at);

CREATE TABLE model_prices (
    provider TEXT NOT NULL COLLATE NOCASE,
    model TEXT NOT NULL COLLATE NOCASE,
    input_per_mtok REAL NOT NULL CHECK (input_per_mtok >= 0),
    output_per_mtok REAL NOT NULL CHECK (output_per_mtok >= 0),
    PRIMARY KEY (provider, model)
) WITHOUT ROWID;

CREATE TABLE budget_limits (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    daily_usd REAL CHECK (daily_usd >= 0),
    monthly_usd REAL CHECK (monthly_usd >= 0)
);

INSERT INTO budget_limits(id) VALUES (1);
