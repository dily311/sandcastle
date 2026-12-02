-- 기억 그래프 주된 대상 분류(MemorySubjectType) 추가 (5-P, ADR-042)
--
-- - `memory_nodes.subject_type`: enum CHECK + 기본값 'unknown'. 기존 행은 자동으로 'unknown'으로 채워진다.
-- - `memory_proposals.proposed_subject_type`: nullable enum CHECK (NULL이면 분류 변경 없음).
-- - `subject_type`은 검색 facet 메타데이터이며 임베딩 본문에는 삽입하지 않는다.

ALTER TABLE memory_nodes
    ADD COLUMN subject_type TEXT NOT NULL DEFAULT 'unknown'
    CHECK (subject_type IN ('person', 'event', 'item', 'place', 'group', 'concept', 'unknown'));

ALTER TABLE memory_proposals
    ADD COLUMN proposed_subject_type TEXT
    CHECK (
        proposed_subject_type IS NULL
        OR proposed_subject_type IN ('person', 'event', 'item', 'place', 'group', 'concept', 'unknown')
    );

CREATE INDEX IF NOT EXISTS idx_memory_nodes_subject_type
    ON memory_nodes (character_id, subject_type, lifecycle);
