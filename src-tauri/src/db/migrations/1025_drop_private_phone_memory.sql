-- M128. Remove the per-room "keep this room's memory separate" switch (memoryPrivate) and the
-- timeline policy machinery that existed only to sync it. A hosted phone room always shares
-- memory with its story; per-conversation memory off (memoryOff) still applies.
DROP TRIGGER IF EXISTS timeline_policy_update;
DROP TRIGGER IF EXISTS timeline_policy_delete;
DROP TRIGGER IF EXISTS timeline_policies_touch_insert;
DROP TRIGGER IF EXISTS timeline_policies_touch_update;
DROP TRIGGER IF EXISTS timeline_policies_tombstone;
DROP TRIGGER IF EXISTS timeline_policies_untombstone;
DROP VIEW IF EXISTS timeline_policy_pending;
DROP VIEW IF EXISTS timeline_private_rooms;
DROP TABLE IF EXISTS timeline_policies;
DELETE FROM sync_tombstones WHERE tbl='timeline_policies';
ALTER TABLE conversation_timelines DROP COLUMN policy_version;
UPDATE conversations SET meta=json_remove(meta,'$.memoryPrivate')
 WHERE json_valid(meta) AND json_extract(meta,'$.memoryPrivate') IS NOT NULL;
