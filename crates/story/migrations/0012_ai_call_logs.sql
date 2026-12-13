CREATE TABLE ai_call_logs (
    id INTEGER PRIMARY KEY,
    task_id TEXT NOT NULL UNIQUE REFERENCES task(id),
    profile_id TEXT NOT NULL,
    request_json TEXT NOT NULL CHECK(json_valid(request_json)),
    response_chars INTEGER NOT NULL,
    finish_reason TEXT,
    duration_ms INTEGER NOT NULL
);
