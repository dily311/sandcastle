-- Finds the few entries of a kind, and the entries of a room, without reading a whole story.
CREATE INDEX idx_event_kind ON event(story_id, kind, seq);
CREATE INDEX idx_event_channel ON event(story_id, channel, seq);
-- Finds the copies of an entry in other branches.
CREATE INDEX idx_event_origin ON event(origin_uid, story_id) WHERE origin_uid IS NOT NULL;
