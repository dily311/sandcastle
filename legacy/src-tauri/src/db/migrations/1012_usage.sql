-- =========================================================
-- 사용량 (CLAUDE.md M2, ADR-006)
-- ---------------------------------------------------------
-- usage_log: 공급자 호출 한 번마다 사용량 (ResourceManager). 작업이 지워져도 사용량은 남긴다
-- =========================================================

CREATE TABLE IF NOT EXISTS usage_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id TEXT REFERENCES generation_tasks(id) ON DELETE SET NULL,
  feature TEXT,
  api_profile_id TEXT,
  model TEXT,
  -- chat: 텍스트 생성 / tts: 음성 / image: 이미지
  kind TEXT NOT NULL,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  -- 음성으로 만든 글자 수
  characters INTEGER NOT NULL DEFAULT 0,
  -- 만든 이미지 장 수
  images INTEGER NOT NULL DEFAULT 0,
  -- 1: 토큰을 앱이 추정 / 0: 공급자가 알려준 값
  estimated INTEGER NOT NULL DEFAULT 1,
  -- 1: 성공 / 0: 실패 (실패해도 요금이 나갈 수 있어 남긴다)
  ok INTEGER NOT NULL DEFAULT 1,
  error TEXT,
  duration_ms INTEGER,
  -- - 호출마다 그때의 단가로 계산한 금액(cost_usd)을 같이 기록한다. 나중에 단가를 고쳐도 지난 기록은 안 바뀐다.
  --   cost_usd가 NULL이면 계산하지 않은 줄(음성·그림·이 기능 이전의 줄). 단가를 몰라 계산하지 못한 호출은 unpriced = 1.
  -- - budget_limits에는 monthly_usd를 더한다. 예전 칸(하루·한 달 토큰, 음성 글자, 그림 장 수)은 더 이상 쓰지 않지만
  --   지우지 않는다(새 한도를 정할 때 비워 "이전 한도" 안내가 사라진다).
  cost_usd REAL,
  unpriced INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_usage_log_created ON usage_log(created_at);
CREATE INDEX IF NOT EXISTS idx_usage_log_task ON usage_log(task_id);

-- =========================================================
-- 단가표 (CLAUDE.md 1-A-3, ADR-007)
-- ---------------------------------------------------------
-- 모델별 단가를 사용자가 적는다. 앱은 가격을 넣어 두지 않는다(가격은 바뀐다).
-- 금액은 사용량 × 단가로 계산한 "추정"이며 화면에도 그렇게 표시한다.
-- 비운 칸은 0으로 계산한다
-- =========================================================

CREATE TABLE IF NOT EXISTS model_prices (
  -- usage_log.model과 같은 문자열
  model TEXT PRIMARY KEY,
  -- 표시용 통화 기호 ("$", "₩" 등)
  currency TEXT NOT NULL DEFAULT '$',
  -- 입력·출력 100만 토큰당
  input_per_mtok REAL,
  output_per_mtok REAL,
  -- 음성 1000자당
  per_1k_chars REAL,
  -- 그림 1장당
  per_image REAL,
  updated_at INTEGER NOT NULL
);

-- =========================================================
-- 사용량 일별 합계 (CLAUDE.md 1-A-4, ADR-007)
-- ---------------------------------------------------------
-- 보존 기간을 고르면 그보다 오래된 사용량 상세(usage_log)를 여기 하루 단위로 합쳐 두고 상세는 지운다.
-- 사용량 합계·예산 한도는 usage_log + usage_daily를 같이 읽으므로 정리 뒤에도 숫자가 같다.
-- 같은 날·같은 묶음의 행이 여러 개여도 된다(전부 더해서 읽음)
-- =========================================================

CREATE TABLE IF NOT EXISTS usage_daily (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  -- 기기 현지 날짜 YYYY-MM-DD
  day TEXT NOT NULL,
  -- 그날 0시 (현지, ms) — 기간 비교용
  day_start INTEGER NOT NULL,
  api_profile_id TEXT,
  model TEXT,
  kind TEXT NOT NULL,
  feature TEXT,
  calls INTEGER NOT NULL DEFAULT 0,
  failed INTEGER NOT NULL DEFAULT 0,
  input_tokens INTEGER NOT NULL DEFAULT 0,
  output_tokens INTEGER NOT NULL DEFAULT 0,
  characters INTEGER NOT NULL DEFAULT 0,
  images INTEGER NOT NULL DEFAULT 0,
  estimated_calls INTEGER NOT NULL DEFAULT 0,
  cost_usd REAL,
  unpriced_calls INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_usage_daily_profile_day ON usage_daily(api_profile_id, day_start);

-- =========================================================
-- 예산 한도 (CLAUDE.md 1-A-1, ADR-007)
-- ---------------------------------------------------------
-- API 프로필별 하루/한 달 상한. NULL = 한도 없음 (행이 없어도 한도 없음)
-- 하루·한 달은 기기의 현지 시각 기준 (오늘 0시 / 이번 달 1일 0시부터)
-- 토큰 = 입력 + 출력, 글자 = 음성으로 만든 글자 수, 그림 = 만든 장 수
-- =========================================================

CREATE TABLE IF NOT EXISTS budget_limits (
  api_profile_id TEXT PRIMARY KEY REFERENCES api_profiles(id) ON DELETE CASCADE,
  daily_tokens INTEGER,
  monthly_tokens INTEGER,
  daily_characters INTEGER,
  monthly_characters INTEGER,
  daily_images INTEGER,
  monthly_images INTEGER,
  monthly_usd REAL,
  updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_usage_log_profile_created ON usage_log(api_profile_id, created_at);

-- AI 호출 기록 (5-E-20-6-7): 보낸 프롬프트·받은 원문·끝난 이유를 작업에 묶어 남긴다.
-- 설정 > 실행 기록에서 펼쳐 본다 (빠른 답장 /gen의 맥락 확인 등). 켜야만 남기고(app-setting aiCallLog, 기본 꺼짐), 최근 200개만 둔다.
-- 기기 전용 — 동기화하지 않는다 (change_tracking UNSYNCED_TABLES).
CREATE TABLE IF NOT EXISTS ai_call_logs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id TEXT,
  profile_id TEXT NOT NULL,
  model TEXT NOT NULL,
  -- 보낸 것: { messages: [{ role, content }], options: { … } }
  request_json TEXT NOT NULL CHECK (json_valid(request_json)),
  -- 받은 원문 (실패·취소면 그때까지 받은 글)
  response_text TEXT NOT NULL DEFAULT '',
  finish_reason TEXT,
  error TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ai_call_logs_task ON ai_call_logs (task_id);
