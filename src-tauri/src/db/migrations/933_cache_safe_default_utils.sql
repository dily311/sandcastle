-- 프롬프트 캐시 보호: 기본 프리셋('default')의 'utils' 블록이 아직 수정되지 않은 기본값이라면
-- 정적 유틸({{img_inprompt}}·{{multi_char}}·{{auto_image}})만 chatHistory 앞에 남기고,
-- 매 턴 바뀔 수 있는 동적 유틸({{vars}}·{{phone_link}})은 chatHistory 뒤 새 블록('default-dynamic-utils')으로 분리한다.

UPDATE prompt_blocks
SET sort_order = 8
WHERE id = 'default-post'
  AND preset_id = 'default'
  AND sort_order = 7
  AND EXISTS (
    SELECT 1 FROM prompt_blocks
    WHERE id = 'default-utils'
      AND preset_id = 'default'
      AND REPLACE(content, char(13), '') =
        '{{img_inprompt}}' || char(10) || '{{multi_char}}' || char(10) || '{{auto_image}}' || char(10) || '{{vars}}' || char(10) || '{{phone_link}}'
  );

INSERT OR IGNORE INTO prompt_blocks (id, preset_id, identifier, block_type, name, role, content, enabled, position, depth, sort_order, triggers_json, created_at, updated_at)
SELECT
  'default-dynamic-utils',
  'default',
  'dynamicUtils',
  'text',
  'Dynamic Context',
  'system',
  '{{vars}}' || char(10) || '{{phone_link}}',
  1,
  'relative',
  NULL,
  7,
  '[]',
  strftime('%s','now') * 1000,
  strftime('%s','now') * 1000
WHERE EXISTS (
  SELECT 1 FROM prompt_blocks
  WHERE id = 'default-utils'
    AND preset_id = 'default'
    AND REPLACE(content, char(13), '') =
      '{{img_inprompt}}' || char(10) || '{{multi_char}}' || char(10) || '{{auto_image}}' || char(10) || '{{vars}}' || char(10) || '{{phone_link}}'
);

UPDATE prompt_blocks
SET content = '{{img_inprompt}}' || char(10) || '{{multi_char}}' || char(10) || '{{auto_image}}'
WHERE id = 'default-utils'
  AND preset_id = 'default'
  AND REPLACE(content, char(13), '') =
    '{{img_inprompt}}' || char(10) || '{{multi_char}}' || char(10) || '{{auto_image}}' || char(10) || '{{vars}}' || char(10) || '{{phone_link}}';
