-- 장기기억의 진행 상태 (M71): 사건·약속 등이 아직 진행 중인지(ongoing) 끝났는지(done). 상태가 없는 기억은 NULL
ALTER TABLE memory_nodes ADD COLUMN event_status TEXT CHECK (event_status IS NULL OR event_status IN ('ongoing', 'done'));
