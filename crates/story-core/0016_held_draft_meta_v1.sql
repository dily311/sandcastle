-- What came with a reply that waits, such as the reasoning, comes along when it is used.
ALTER TABLE held_drafts ADD COLUMN meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json));
