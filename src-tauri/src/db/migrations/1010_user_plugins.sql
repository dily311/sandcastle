-- 커뮤니티 플러그인 (CLAUDE.md 6-D-1, ADR-012).
-- 설치된 것 = 앱 데이터의 plugins/<id>/ 폴더(manifest.json). 이 표는 기기마다의 상태만 둔다:
-- 켜짐(기본 꺼짐), 켤 때 사용자가 허락한 권한, 설치한 코드의 해시. 동기화하지 않는다(change_tracking::UNSYNCED_TABLES).
CREATE TABLE IF NOT EXISTS user_plugins (
  id TEXT PRIMARY KEY NOT NULL,
  -- manifest의 이름 (휴지통 목록에 보임)
  name TEXT NOT NULL DEFAULT '',
  version TEXT NOT NULL DEFAULT '',
  enabled INTEGER NOT NULL DEFAULT 0,
  -- JSON 배열: 켤 때 동의한 권한
  granted TEXT NOT NULL DEFAULT '[]',
  code_hash TEXT NOT NULL DEFAULT '',
  installed_at INTEGER NOT NULL DEFAULT 0,
  -- 메시지 후처리 방식 (CLAUDE.md 6-D-4, ADR-012): notes = 표시만(기본) / fix = 자동 고침.
  -- 플러그인이 글을 바꾸는 것은 사용자가 "자동 고침"을 고른 플러그인만. 기기마다 (user_plugins는 동기화 안 함).
  process_mode TEXT NOT NULL DEFAULT 'notes',
  -- 플러그인의 AI 호출 (CLAUDE.md 6-D-7, ADR-012): 사용자가 누른 명령 밖에서(훅·패널) 플러그인이 스스로 AI를 부르게 할지.
  -- 기본 꺼짐 — 꺼져 있으면 사용자가 누른 명령 안에서만, 패널은 호출마다 확인을 받는다. 기기마다 (user_plugins는 동기화 안 함)
  ai_auto INTEGER NOT NULL DEFAULT 0,
  -- 플러그인 판 폴더 (CLAUDE.md 1-F-1, ADR-012 갱신): 플러그인 a의 폴더는 plugins/a/<판>/ 들이고, 지금 쓰는 판 폴더 이름을 기기마다 기억한다.
  -- 비어 있으면(예전 행) 판 문자열과 같은 이름의 폴더, 그것도 없으면 가장 새 판. 기기마다 따로 (user_plugins와 같이 동기화 안 함).
  active_dir TEXT NOT NULL DEFAULT '',
  updated_at INTEGER NOT NULL DEFAULT 0
);

-- 커뮤니티 플러그인의 작은 저장소 (CLAUDE.md 6-D-2, ADR-012: `storage` 권한).
-- 플러그인마다 키-값(값은 JSON 글자). 플러그인을 지우면(휴지통) 같이 떠지고, 되살리면 같이 돌아온다(FK CASCADE).
-- 기기마다 따로 (동기화 안 함 — change_tracking::UNSYNCED_TABLES).
CREATE TABLE IF NOT EXISTS user_plugin_storage (
  plugin_id TEXT NOT NULL REFERENCES user_plugins(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value TEXT NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (plugin_id, key)
);

-- 고치기 제안 (CLAUDE.md 6-D-3, ADR-012). 플러그인(나중에는 에이전트 5-B)이 데이터를 바로 바꾸지 않고 제안을 만들면,
-- 사용자가 바뀌는 칸을 보고 적용/거절한다. 적용한 것은 되돌릴 수 있게 전과 후를 남긴다.
-- 기기마다 따로 (동기화 안 함 — 적용한 결과의 행은 원래 테이블에서 동기화된다).
CREATE TABLE IF NOT EXISTS change_proposals (
  id TEXT PRIMARY KEY NOT NULL,
  -- 누가: plugin:<id> / agent:<id>
  source TEXT NOT NULL,
  -- character / persona / lorebook / lorebook_entry / message
  kind TEXT NOT NULL,
  -- update / create
  op TEXT NOT NULL,
  -- 고칠 행 (create는 적용한 뒤 만든 행)
  target_id TEXT,
  -- create의 부모 (lorebook_entry의 book_id)
  parent_id TEXT,
  -- 보여줄 이름 (제안할 때의 이름·제목)
  target_label TEXT NOT NULL DEFAULT '',
  -- JSON {칸: 값}: 제안할 때의 값 / 바꿀 값
  before_json TEXT NOT NULL DEFAULT '{}',
  after_json TEXT NOT NULL,
  reason TEXT NOT NULL DEFAULT '',
  -- pending / applied / rejected / reverted
  status TEXT NOT NULL DEFAULT 'pending',
  created_at INTEGER NOT NULL,
  decided_at INTEGER
);
CREATE INDEX change_proposals_status ON change_proposals(status, created_at);
