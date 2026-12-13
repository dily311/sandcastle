-- M124. Host id is the stable timeline key. Standalone phones have no timeline.
CREATE TABLE conversation_timelines (
 id TEXT PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
 parent_timeline_id TEXT REFERENCES conversation_timelines(id) ON DELETE SET NULL,
 fork_event_seq INTEGER, head_event_seq INTEGER NOT NULL DEFAULT 0,
 policy_version TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE VIEW timeline_channels AS
 SELECT c.id AS room, t.id AS timeline_id, t.head_event_seq AS head
 FROM conversations c JOIN conversation_timelines t ON t.id=COALESCE(c.host_conversation_id,c.id);
CREATE TABLE timeline_events (
 id TEXT PRIMARY KEY, timeline_id TEXT NOT NULL REFERENCES conversation_timelines(id) ON DELETE CASCADE,
 seq INTEGER NOT NULL CHECK(seq>0), room TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE, kind TEXT NOT NULL, source_id TEXT NOT NULL,
 visible_at INTEGER NOT NULL, payload TEXT, origin_event_id TEXT, updated_at INTEGER NOT NULL DEFAULT 0,
 UNIQUE(timeline_id,seq)
);
CREATE INDEX timeline_sources ON timeline_events(room,kind,source_id,seq);
CREATE INDEX timeline_lookup ON timeline_events(kind,source_id);
CREATE TABLE timeline_policies (
 id TEXT PRIMARY KEY REFERENCES conversation_timelines(id) ON DELETE CASCADE,
 version TEXT NOT NULL, private_rooms TEXT NOT NULL DEFAULT '[]', updated_at INTEGER NOT NULL DEFAULT 0
);
CREATE VIEW timeline_private_rooms AS
 SELECT t.timeline_id, t.room FROM timeline_channels t JOIN conversations c ON c.id=t.room
 WHERE json_extract(CASE WHEN json_valid(c.meta) THEN c.meta END,'$.memoryPrivate')=1;
-- A matching revision alone is insufficient when the room row had a merge conflict.
CREATE VIEW timeline_policy_pending AS
 SELECT t.id FROM conversation_timelines t LEFT JOIN timeline_policies p ON p.id=t.id
 WHERE t.policy_version<>COALESCE(p.version,'')
 OR EXISTS(SELECT room FROM timeline_private_rooms WHERE timeline_id=t.id
           EXCEPT SELECT value FROM json_each(p.private_rooms))
 OR EXISTS(SELECT value FROM json_each(p.private_rooms)
           EXCEPT SELECT room FROM timeline_private_rooms WHERE timeline_id=t.id);

-- Local guards are set and cleared inside one writer transaction, never across commits.
CREATE TABLE timeline_guards (id TEXT PRIMARY KEY);
CREATE TABLE timeline_operations (id TEXT PRIMARY KEY, request TEXT NOT NULL, result TEXT NOT NULL);
CREATE TABLE proactive_routes (
 id TEXT PRIMARY KEY, room TEXT REFERENCES conversations(id) ON DELETE SET NULL, revision INTEGER NOT NULL DEFAULT 1, expected_head INTEGER
);
CREATE TABLE timeline_pending (
 message_id TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE, due INTEGER NOT NULL
);
CREATE INDEX timeline_pending_due ON timeline_pending(due);
CREATE VIEW timeline_messages AS
 SELECT m.id,m.conversation_id AS room,c.timeline_id,COALESCE(m.created_at,0) AS created,
 CAST(json_extract(CASE WHEN json_valid(m.meta) THEN m.meta END,'$.info.deliverAt') AS INTEGER) AS due
 FROM messages m JOIN timeline_channels c ON c.room=m.conversation_id;
INSERT INTO conversation_timelines(id)
 SELECT id FROM conversations WHERE host_conversation_id IS NULL AND COALESCE(mode,'chat')='chat';
INSERT INTO timeline_pending SELECT id,due FROM timeline_messages WHERE due>CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
WITH history AS (
 SELECT c.timeline_id, c.room, 'room' kind,c.room source,COALESCE(r.created_at,0) at_time
 FROM timeline_channels c JOIN conversations r ON r.id=c.room WHERE c.room<>c.timeline_id
 UNION ALL SELECT timeline_id,room,'message',id,COALESCE(due,created) FROM timeline_messages WHERE due IS NULL OR due<=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)
 UNION ALL SELECT t.id,t.id,'post',p.id,p.created_at FROM sns_posts p JOIN conversation_timelines t ON t.id=p.host_conversation_id
 UNION ALL SELECT t.id,t.id,'comment',s.id,s.created_at FROM sns_comments s JOIN sns_posts p ON p.id=s.post_id JOIN conversation_timelines t ON t.id=p.host_conversation_id
)
INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT kind||':'||source,timeline_id,ROW_NUMBER() OVER(PARTITION BY timeline_id ORDER BY at_time,kind='comment',kind<>'room',room,source),room,kind,source,at_time FROM history;
UPDATE conversation_timelines SET head_event_seq=COALESCE((SELECT MAX(seq) FROM timeline_events WHERE timeline_id=conversation_timelines.id),0);

CREATE TRIGGER timeline_advance AFTER INSERT ON timeline_events BEGIN
 UPDATE conversation_timelines SET head_event_seq=NEW.seq WHERE id=NEW.timeline_id AND head_event_seq<NEW.seq;
END;
CREATE TRIGGER timeline_start AFTER INSERT ON conversations WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO conversation_timelines(id) SELECT NEW.id WHERE NEW.host_conversation_id IS NULL AND COALESCE(NEW.mode,'chat')='chat';
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'room:'||NEW.id,id,head_event_seq+1,NEW.id,'room',NEW.id,CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM conversation_timelines WHERE id=NEW.host_conversation_id;
END;

-- Pending rows do not consume a story number. Flush due rows before a later write.
CREATE VIEW timeline_due AS
 SELECT p.message_id, p.due, c.room,c.timeline_id,c.head+
 ROW_NUMBER() OVER(PARTITION BY c.timeline_id ORDER BY p.due,p.message_id) AS seq
 FROM timeline_pending p JOIN messages m ON m.id=p.message_id JOIN timeline_channels c ON c.room=m.conversation_id
 WHERE p.due<=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
-- Delivery must include the message body even in an incremental export.
CREATE TRIGGER timeline_publish AFTER INSERT ON timeline_events
 WHEN NEW.kind='message' AND EXISTS(SELECT 1 FROM timeline_pending WHERE message_id=NEW.source_id) BEGIN
 UPDATE messages SET updated_at=CAST((julianday('now')-2440587.5)*86400000 AS INTEGER) WHERE id=NEW.source_id;
END;
CREATE TRIGGER timeline_message AFTER INSERT ON messages WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'message:'||message_id,timeline_id,seq,room,'message',message_id,due FROM timeline_due;
 DELETE FROM timeline_pending WHERE EXISTS(SELECT 1 FROM timeline_events WHERE id='message:'||timeline_pending.message_id);
 INSERT INTO timeline_pending SELECT id,due FROM timeline_messages WHERE id=NEW.id AND due>CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'message:'||NEW.id,timeline_id,head+1,room,'message',NEW.id,CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM timeline_channels
 WHERE room=NEW.conversation_id AND NOT EXISTS(SELECT 1 FROM timeline_pending WHERE message_id=NEW.id);
END;
CREATE TRIGGER timeline_edit AFTER UPDATE OF content ON messages
 WHEN NEW.content IS NOT OLD.content AND NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at,payload)
 SELECT lower(hex(randomblob(16))),timeline_id,head+1,room,'edit',NEW.id,CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER),json_object('previous',OLD.content)
 FROM timeline_channels WHERE room=NEW.conversation_id AND EXISTS(SELECT 1 FROM timeline_events WHERE id='message:'||NEW.id);
END;
CREATE TRIGGER timeline_erase AFTER DELETE ON messages BEGIN
 UPDATE timeline_events SET payload=NULL WHERE kind='edit' AND source_id=OLD.id;
END;
CREATE TRIGGER timeline_post AFTER INSERT ON sns_posts WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'post:'||NEW.id,id,head_event_seq+1,id,'post',NEW.id,CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM conversation_timelines WHERE id=NEW.host_conversation_id;
END;
CREATE TRIGGER timeline_comment AFTER INSERT ON sns_comments WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'comment:'||NEW.id,t.id,head_event_seq+1,t.id,'comment',NEW.id,CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) FROM conversation_timelines t JOIN sns_posts p ON p.host_conversation_id=t.id WHERE p.id=NEW.post_id;
END;

-- M125: an actor's claim is distinct from the person or object it describes.
CREATE TABLE memory_facts(
 timeline_id TEXT NOT NULL REFERENCES conversation_timelines(id) ON DELETE CASCADE,
 fact_id TEXT NOT NULL, field TEXT NOT NULL, subject_id TEXT,
 PRIMARY KEY(timeline_id,fact_id,field)
);
CREATE TABLE memory_evidence(
 timeline_id TEXT NOT NULL, fact_id TEXT NOT NULL, field TEXT NOT NULL,
 node_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
 rev INTEGER NOT NULL, event_id TEXT NOT NULL REFERENCES timeline_events(id) ON DELETE CASCADE,
 PRIMARY KEY(node_id,rev,event_id,field),
 FOREIGN KEY(timeline_id,fact_id,field) REFERENCES memory_facts ON DELETE CASCADE
);
CREATE INDEX memory_by_event ON memory_evidence(event_id);
CREATE TABLE memory_knowledge(
 timeline_id TEXT NOT NULL, actor_id TEXT NOT NULL, fact_id TEXT NOT NULL, field TEXT NOT NULL,
 node_id TEXT NOT NULL, rev INTEGER NOT NULL, via_event_id TEXT NOT NULL,
 learned_seq INTEGER NOT NULL, until_seq INTEGER CHECK(until_seq>learned_seq),
 PRIMARY KEY(timeline_id,actor_id,fact_id,field,learned_seq),
 FOREIGN KEY(node_id,rev,via_event_id,field) REFERENCES memory_evidence ON DELETE CASCADE,
 FOREIGN KEY(timeline_id,fact_id,field) REFERENCES memory_facts ON DELETE CASCADE
);
CREATE INDEX memory_via ON memory_knowledge(node_id,rev,via_event_id);
CREATE TRIGGER memory_interval_insert BEFORE INSERT ON memory_knowledge BEGIN
 SELECT RAISE(ABORT,'invalid memory source') WHERE NOT EXISTS (
 SELECT 1 FROM memory_evidence e JOIN timeline_events t ON t.id=e.event_id AND t.timeline_id=e.timeline_id
 WHERE e.timeline_id=NEW.timeline_id AND e.fact_id=NEW.fact_id AND e.field=NEW.field AND e.node_id=NEW.node_id
 AND e.rev=NEW.rev AND e.event_id=NEW.via_event_id AND t.seq<=NEW.learned_seq);
 SELECT RAISE(ABORT,'overlapping knowledge interval') WHERE EXISTS (
 SELECT 1 FROM memory_knowledge k WHERE k.timeline_id=NEW.timeline_id AND k.actor_id=NEW.actor_id
 AND k.fact_id=NEW.fact_id AND k.field=NEW.field
 AND (NEW.until_seq IS NULL OR k.learned_seq<NEW.until_seq) AND (k.until_seq IS NULL OR NEW.learned_seq<k.until_seq));
END;
CREATE TRIGGER memory_interval_update BEFORE UPDATE ON memory_knowledge BEGIN
 SELECT RAISE(ABORT,'invalid memory source') WHERE NOT EXISTS (
 SELECT 1 FROM memory_evidence e JOIN timeline_events t ON t.id=e.event_id AND t.timeline_id=e.timeline_id
 WHERE e.timeline_id=NEW.timeline_id AND e.fact_id=NEW.fact_id AND e.field=NEW.field AND e.node_id=NEW.node_id
 AND e.rev=NEW.rev AND e.event_id=NEW.via_event_id AND t.seq<=NEW.learned_seq);
 SELECT RAISE(ABORT,'overlapping knowledge interval') WHERE EXISTS (
 SELECT 1 FROM memory_knowledge k WHERE k.timeline_id=NEW.timeline_id AND k.actor_id=NEW.actor_id
 AND k.fact_id=NEW.fact_id AND k.field=NEW.field AND k.rowid<>OLD.rowid
 AND (NEW.until_seq IS NULL OR k.learned_seq<NEW.until_seq) AND (k.until_seq IS NULL OR NEW.learned_seq<k.until_seq));
END;
CREATE TRIGGER memory_invalidate_0 BEFORE DELETE ON messages  BEGIN
 DELETE FROM memory_evidence WHERE event_id='message:'||OLD.id;
 UPDATE memory_nodes SET source_stale=1 WHERE id IN (SELECT node_id FROM memory_node_sources WHERE source_kind='message' AND source_id=OLD.id);
 UPDATE memory_summaries SET stale=1 WHERE conversation_id=OLD.conversation_id AND EXISTS(SELECT 1 FROM json_each(msg_ids) WHERE value=OLD.id);
END;
CREATE TRIGGER memory_invalidate_1 BEFORE UPDATE OF content,meta ON messages
 WHEN OLD.content IS NOT NEW.content OR (
  json_valid(NEW.meta) AND (
    json_extract(NEW.meta,'$.hidden')=1 OR json_extract(NEW.meta,'$.seenOnly')=1
    OR json_extract(NEW.meta,'$.info.peek')=1
  )
 ) BEGIN
 DELETE FROM memory_evidence WHERE event_id='message:'||OLD.id;
 UPDATE memory_nodes SET source_stale=1 WHERE id IN (SELECT node_id FROM memory_node_sources WHERE source_kind='message' AND source_id=OLD.id);
 UPDATE memory_summaries SET stale=1 WHERE conversation_id=OLD.conversation_id AND EXISTS(SELECT 1 FROM json_each(msg_ids) WHERE value=OLD.id);
END;

CREATE TRIGGER conversation_timelines_touch_insert AFTER INSERT ON conversation_timelines WHEN NEW.updated_at=0 BEGIN UPDATE conversation_timelines SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER conversation_timelines_touch_update AFTER UPDATE ON conversation_timelines WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conversation_timelines SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER conversation_timelines_tombstone AFTER DELETE ON conversation_timelines BEGIN INSERT OR REPLACE INTO sync_tombstones(tbl,key,deleted_at) VALUES('conversation_timelines',json_array(OLD.id),CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER conversation_timelines_untombstone AFTER INSERT ON conversation_timelines BEGIN DELETE FROM sync_tombstones WHERE tbl='conversation_timelines' AND key=json_array(NEW.id); END;
CREATE TRIGGER timeline_events_touch_insert AFTER INSERT ON timeline_events WHEN NEW.updated_at=0 BEGIN UPDATE timeline_events SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER timeline_events_touch_update AFTER UPDATE ON timeline_events WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE timeline_events SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER timeline_events_tombstone AFTER DELETE ON timeline_events BEGIN INSERT OR REPLACE INTO sync_tombstones(tbl,key,deleted_at) VALUES('timeline_events',json_array(OLD.id),CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER timeline_events_untombstone AFTER INSERT ON timeline_events BEGIN DELETE FROM sync_tombstones WHERE tbl='timeline_events' AND key=json_array(NEW.id); END;
CREATE TRIGGER timeline_policies_touch_insert AFTER INSERT ON timeline_policies WHEN NEW.updated_at=0 BEGIN UPDATE timeline_policies SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER timeline_policies_touch_update AFTER UPDATE ON timeline_policies WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE timeline_policies SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid=NEW.rowid; END;
CREATE TRIGGER timeline_policies_tombstone AFTER DELETE ON timeline_policies BEGIN INSERT OR REPLACE INTO sync_tombstones(tbl,key,deleted_at) VALUES('timeline_policies',json_array(OLD.id),CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER timeline_policies_untombstone AFTER INSERT ON timeline_policies BEGIN DELETE FROM sync_tombstones WHERE tbl='timeline_policies' AND key=json_array(NEW.id); END;
UPDATE conversation_timelines SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);
UPDATE timeline_events SET updated_at=CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER);

CREATE TRIGGER timeline_proactive_check BEFORE INSERT ON messages
 WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) AND json_extract(CASE WHEN json_valid(NEW.meta) THEN NEW.meta END,'$.info.proactive')=1
 AND EXISTS(SELECT 1 FROM proactive_routes WHERE room=NEW.conversation_id AND expected_head IS NOT NULL)
 BEGIN
 SELECT RAISE(ABORT,'선톡을 준비하는 중 이야기가 변경되었습니다')
 WHERE NOT EXISTS (SELECT 1 FROM proactive_routes r LEFT JOIN timeline_channels c ON c.room=r.room
 WHERE r.room=NEW.conversation_id AND r.expected_head=COALESCE(c.head,0));
END;
CREATE TRIGGER timeline_route_cancel AFTER UPDATE OF room ON proactive_routes WHEN OLD.room IS NOT NULL AND OLD.room IS NOT NEW.room BEGIN
 DELETE FROM messages WHERE conversation_id=OLD.room AND json_extract(meta,'$.info.proactive')=1
 AND json_extract(meta,'$.info.deliverAt')>CAST((julianday('now')-2440587.5)*86400000 AS INTEGER);
END;
CREATE TRIGGER timeline_policy_update AFTER UPDATE OF meta ON conversations
 WHEN NOT EXISTS(SELECT 1 FROM timeline_guards)
 AND json_extract(CASE WHEN json_valid(NEW.meta) THEN NEW.meta END,'$.memoryPrivate') IS NOT json_extract(CASE WHEN json_valid(OLD.meta) THEN OLD.meta END,'$.memoryPrivate')
 BEGIN
 UPDATE conversation_timelines SET policy_version=lower(hex(randomblob(16))) WHERE id=COALESCE(NEW.host_conversation_id,NEW.id);
 INSERT INTO timeline_policies(id,version,private_rooms)
 SELECT id,policy_version,(SELECT json_group_array(room) FROM timeline_private_rooms WHERE timeline_id=t.id)
 FROM conversation_timelines t WHERE id=COALESCE(NEW.host_conversation_id,NEW.id)
 ON CONFLICT(id) DO UPDATE SET version=excluded.version,private_rooms=excluded.private_rooms;
END;
CREATE TRIGGER timeline_policy_delete AFTER DELETE ON conversations
 WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) AND OLD.host_conversation_id IS NOT NULL
 AND json_extract(CASE WHEN json_valid(OLD.meta) THEN OLD.meta END,'$.memoryPrivate')=1 BEGIN
 UPDATE conversation_timelines SET policy_version=lower(hex(randomblob(16))) WHERE id=OLD.host_conversation_id;
 UPDATE timeline_policies SET version=(SELECT policy_version FROM conversation_timelines WHERE id=OLD.host_conversation_id),
 private_rooms=(SELECT json_group_array(room) FROM timeline_private_rooms WHERE timeline_id=OLD.host_conversation_id)
 WHERE id=OLD.host_conversation_id;
END;
CREATE TRIGGER timeline_detach AFTER UPDATE OF mode ON conversations
 WHEN NEW.mode='chat' AND OLD.mode='phone' AND NEW.host_conversation_id IS NULL AND NOT EXISTS(SELECT 1 FROM timeline_guards) BEGIN
 INSERT INTO conversation_timelines(id) VALUES(NEW.id);
 DELETE FROM timeline_events WHERE room=NEW.id AND timeline_id<>NEW.id;
 INSERT INTO timeline_events(id,timeline_id,seq,room,kind,source_id,visible_at)
 SELECT 'message:'||id,NEW.id,ROW_NUMBER() OVER(ORDER BY seq),NEW.id,'message',id,COALESCE(created_at,0) FROM messages WHERE conversation_id=NEW.id;
END;

-- A later, already public turn supersedes a pre-generated proactive.
-- Never cancel a delivery which is itself being published by the same flush.
CREATE TRIGGER timeline_supersede_pending AFTER INSERT ON timeline_events
 WHEN NOT EXISTS(SELECT 1 FROM timeline_guards) AND EXISTS(SELECT 1 FROM timeline_pending)
 BEGIN
 DELETE FROM messages WHERE id IN (
   SELECT p.message_id FROM timeline_pending p JOIN messages m ON m.id=p.message_id
   JOIN timeline_channels c ON c.room=m.conversation_id
   WHERE c.timeline_id=NEW.timeline_id AND p.due>CAST((julianday('now')-2440587.5)*86400000 AS INTEGER)
     AND json_extract(m.meta,'$.info.proactive')=1
 );
END;
CREATE TRIGGER timeline_stale_route BEFORE INSERT ON messages
 WHEN NOT EXISTS(SELECT 1 FROM timeline_guards)
 AND json_extract(CASE WHEN json_valid(NEW.meta) THEN NEW.meta END,'$.info.routeRevision') IS NOT NULL
 BEGIN
 SELECT RAISE(ABORT,'먼저 연락할 방이 변경되었습니다') WHERE NOT EXISTS(
 SELECT 1 FROM proactive_routes r WHERE r.room=NEW.conversation_id AND r.revision=json_extract(NEW.meta,'$.info.routeRevision'));
END;
