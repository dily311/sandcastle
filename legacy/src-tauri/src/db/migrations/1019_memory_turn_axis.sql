-- 장기기억의 시간 기준을 턴(메시지 seq)으로 (M75): 이야기 속 기억의 시작·끝·만료를 그 기억이 속한 대화(게임은 세션 진행)의 seq로 잰다.
-- 현실 시각 칸(valid_*_real·expires_at_real)은 현실 일정(frame = 'real')과 턴이 없는 기억(SNS)에만 쓴다.
ALTER TABLE memory_nodes ADD COLUMN valid_from_seq INTEGER;
ALTER TABLE memory_nodes ADD COLUMN valid_until_seq INTEGER;
ALTER TABLE memory_nodes ADD COLUMN expires_at_seq INTEGER;

-- 시작 턴: 처음 근거가 된 메시지
UPDATE memory_nodes SET valid_from_seq = created_source_seq
 WHERE frame = 'story' AND created_source_seq IS NOT NULL AND (conversation_id IS NOT NULL OR game_session_id IS NOT NULL);

-- 끝난 턴·만료 턴: 그 시각까지 쓰인 마지막 메시지 (대화 기억만, 이미 지난 시각만 옮김)
UPDATE memory_nodes SET valid_until_seq = (
    SELECT MAX(m.seq) FROM messages m WHERE m.conversation_id = memory_nodes.conversation_id AND m.created_at <= memory_nodes.valid_until_real)
 WHERE frame = 'story' AND conversation_id IS NOT NULL AND valid_until_real IS NOT NULL;
UPDATE memory_nodes SET expires_at_seq = (
    SELECT MAX(m.seq) FROM messages m WHERE m.conversation_id = memory_nodes.conversation_id AND m.created_at <= memory_nodes.expires_at_real)
 WHERE frame = 'story' AND conversation_id IS NOT NULL AND expires_at_real IS NOT NULL
   AND expires_at_real <= CAST(strftime('%s', 'now') AS INTEGER) * 1000;

-- 턴으로 옮긴 이야기 기억의 현실 시각은 지운다 (기록 시각 created_at·updated_at은 그대로)
UPDATE memory_nodes SET valid_from_real = NULL WHERE frame = 'story' AND valid_from_seq IS NOT NULL;
UPDATE memory_nodes SET valid_until_real = NULL WHERE frame = 'story' AND valid_until_seq IS NOT NULL;
UPDATE memory_nodes SET expires_at_real = NULL WHERE frame = 'story' AND expires_at_seq IS NOT NULL;
