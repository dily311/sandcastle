-- 세션별 플레이 화면 (4-B-3, 게임 ADR-016): NULL = 템플릿의 기본 화면.
-- 화면만 고르는 값이라 게임 데이터·진행 상태는 바꾸지 않는다. 분기하면 같이 복사한다.
ALTER TABLE game_session_options ADD COLUMN screen TEXT;
