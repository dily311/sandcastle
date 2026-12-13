ALTER TABLE task ADD COLUMN run_by TEXT NOT NULL DEFAULT 'user' CHECK (run_by IN ('user', 'auto'));
