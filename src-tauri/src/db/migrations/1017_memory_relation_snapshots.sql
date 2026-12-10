-- M60 관계도 스냅샷: 고급 기억의 조각 요약마다 그 시점의 인물 관계도 (JSON [{from, to, label, tone}], 받지 않았으면 NULL)
ALTER TABLE memory_summaries ADD COLUMN relations TEXT;
