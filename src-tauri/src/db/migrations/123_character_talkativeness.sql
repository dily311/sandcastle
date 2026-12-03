-- 수다스러움 (ADR-038 ③, roadmap 5-J-3): 캐릭터마다 0~100, 기본 50. 폰 주인과 상관없는 캐릭터의 성격.
-- 답장 빠르기(W)와 선톡 횟수(λ)에 쓴다. 연락처마다의 호감도(ADR-036 ⑤)는 없앤다.
ALTER TABLE characters ADD COLUMN talkativeness INTEGER NOT NULL DEFAULT 50;
ALTER TABLE phone_links DROP COLUMN affection;
