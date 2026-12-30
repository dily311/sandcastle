-- Local payment recovery only. A restore invalidates these anchors and fences.
CREATE TABLE pending_image_results (
    request_id TEXT PRIMARY KEY,
    ledger_key TEXT NOT NULL UNIQUE,
    input_fingerprint TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('in_flight','pending_attach','attached','failed','uncertain')),
    prompt TEXT NOT NULL,
    story_id TEXT,
    anchor_seq INTEGER,
    anchor_event_uid TEXT,
    anchor_event_rev INTEGER,
    anchor_at_ms INTEGER,
    visibility_epoch INTEGER,
    restore_generation INTEGER,
    persona_id TEXT,
    blob_sha256 TEXT,
    mime_type TEXT,
    byte_len INTEGER,
    seed INTEGER,
    event_seq INTEGER,
    result_json TEXT,
    error_code TEXT,
    dispatched_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_pending_image_results_status ON pending_image_results(status, updated_at);
