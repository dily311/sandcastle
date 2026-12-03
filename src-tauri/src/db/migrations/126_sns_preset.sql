-- 폰 SNS 기본 프리셋 (5-M-11, ADR-040 추가): 새로고침·답글·반응이 이 프리셋으로 조립된다 (설정 sns.presetId로 바꿀 수 있음).
-- 지시는 {{sns_rules}}(앱 프롬프트 슬롯), 계정은 {{sns_accounts}}, 최근 일·글타래는 사용자 메시지(대화 기록 자리) — 월드인포 키워드도 거기서 찾는다.
-- 응답 몫이 크다: 게시물 여러 개의 JSON, 추론 모델은 생각에 쓴 토큰도 응답 몫에서 빠짐.
INSERT OR IGNORE INTO prompt_presets (id, name, description, preset_type, source_format, config_json, settings_json, created_at, updated_at) VALUES
('sns', 'SNS', 'Phone SNS feed, replies and reactions. Edit freely or duplicate it.', 'chat_completion', 'native', '{}',
 '{"temperature":1,"max_tokens":16000,"context_size":32768,"top_p":0.95,"stream":false}',
 strftime('%s','now') * 1000, strftime('%s','now') * 1000);

INSERT OR IGNORE INTO prompt_blocks (id, preset_id, identifier, block_type, name, role, content, enabled, position, depth, sort_order, triggers_json, created_at, updated_at) VALUES
('sns-main', 'sns', 'main', 'text', 'SNS Rules', 'system', '{{sns_rules}}', 1, 'relative', NULL, 0, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-wi', 'sns', 'worldInfoBefore', 'text', 'World Info', 'system', '', 1, 'relative', NULL, 1, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-accounts', 'sns', 'sns_accounts', 'text', 'Accounts', 'system', '[Accounts]
{{sns_accounts}}', 1, 'relative', NULL, 2, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-history', 'sns', 'chatHistory', 'text', 'Recent Events', 'system', '', 1, 'relative', NULL, 3, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000);
