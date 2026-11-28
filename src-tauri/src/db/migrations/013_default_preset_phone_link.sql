-- 5-H-2 (ADR-034 ⓔ): 폰 ↔ 대화 연결 글은 프리셋 매크로 {{phone_link}} 자리에만 들어간다.
-- 기본 프리셋의 'utils' 블록 끝에 그 자리를 더한다 (연결을 켜지 않았으면 빈 글이라 빠짐). 사용자가 이미 넣었으면 그대로
UPDATE prompt_blocks
   SET content = content || '
{{phone_link}}'
 WHERE id = 'default-utils'
   AND lower(content) NOT LIKE '%{{phone_link}}%';
