-- 공유 메모리 단계 없앰 (M76): 이어진 대화(대화방 폰 ↔ 호스트)는 기억을 공유 여부와 상관없이 맥락에 맞으면 떠올린다.
-- 정적 블록에는 고정한 기억만 들어간다. 남아 있던 공유·공유 대기·제외 상태는 모두 이 대화 기억(local)으로
UPDATE memory_nodes SET promotion = 'local' WHERE promotion <> 'local';
