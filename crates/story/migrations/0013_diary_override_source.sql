ALTER TABLE diary_user_state ADD COLUMN override_source TEXT;

UPDATE diary_user_state AS u SET override_source = (
    SELECT d.source_key FROM diary_cache d
    WHERE d.story=u.story AND d.person=u.person AND d.story_day=u.story_day
) WHERE override_text IS NOT NULL;
