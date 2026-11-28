//! 다인봇의 등장인물 (5-F-2, ADR-023): 대화에 걸린 로어북의 '캐릭터' 분류 항목.
//! 등장인물이 있으면 다인봇 지시(`{{multi_char}}`)를 보내고(5-F-2-1), 대필은 그 이름들에서 자른다(5-D-1).

/// 등장인물로 보는 로어북 분류 (ADR-023)
pub const CAST_CATEGORY: &str = "캐릭터";

/// 여러 캐릭터 대화의 등장인물 이름: 켜진 로어북 '캐릭터' 분류 항목의 제목, 없으면 첫 키워드 (겹치면 한 번)
pub fn cast_names(entries: &[crate::models::conversation::WorldInfoEntry]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for e in entries.iter().filter(|e| e.enabled && e.category.trim() == CAST_CATEGORY) {
        let name = match e.comment.trim() {
            "" => e.keys.first().map(|k| k.trim().to_string()).unwrap_or_default(),
            c => c.to_string(),
        };
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// 다인봇 지시 (프리셋 블록의 `{{multi_char}}` 자리). 등장인물이 없으면 None — 지시를 보내지 않는다
pub fn multi_char_prompt(entries: &[crate::models::conversation::WorldInfoEntry], preset: &crate::service::app_prompts::PresetPrompts) -> Option<String> {
    let names = cast_names(entries);
    (!names.is_empty()).then(|| crate::service::app_prompts::multi_char(&names, preset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cast_names_come_from_enabled_character_entries() {
        let e = |comment: &str, keys: &[&str], category: &str, enabled: bool| crate::models::conversation::WorldInfoEntry {
            id: comment.into(),
            book_id: "b".into(),
            keys: keys.iter().map(|k| k.to_string()).collect(),
            secondary_keys: vec![],
            content: String::new(),
            enabled,
            priority: 0,
            constant: false,
            comment: comment.into(),
            category: category.into(),
        };
        let entries = [
            e("유나", &["유나"], "캐릭터", true),
            e("", &["세라", "S"], "캐릭터", true),
            e("유나", &[], "캐릭터", true),
            e("숲", &["숲"], "장소", true),
            e("꺼짐", &["꺼짐"], "캐릭터", false),
        ];
        assert_eq!(cast_names(&entries), vec!["유나".to_string(), "세라".to_string()]);
    }

    /// 5-F-2-1: 등장인물이 있을 때만 다인봇 지시 (이름이 채워짐)
    #[test]
    fn multi_char_prompt_only_with_a_cast() {
        let none = crate::service::app_prompts::PresetPrompts::default();
        assert_eq!(multi_char_prompt(&[], &none), None);
        let e = crate::models::conversation::WorldInfoEntry {
            id: "1".into(),
            book_id: "b".into(),
            keys: vec!["유나".into()],
            secondary_keys: vec![],
            content: String::new(),
            enabled: true,
            priority: 0,
            constant: false,
            comment: "유나".into(),
            category: CAST_CATEGORY.into(),
        };
        let p = multi_char_prompt(&[e], &none).expect("등장인물이 있음");
        assert!(p.starts_with("[Multiple characters]") && p.contains("유나"), "{p}");
    }
}
