//! 언어별 기억 그래프 텍스트 규칙 분리 (`ko` · `en` · `ja` · `zh`, 5-P-9).
//!
//! - 단일 배열에 한·영 추임새/부정어를 섞어 넣지 않고 언어 버킷(`LangMemoryRules`)으로 분리한다.
//! - 유니코드 스크립트로 입력 텍스트의 주 언어를 1차 감지하고, 중립 문자일 때 호출자 폴백 언어(`fallback_lang`)를 쓴다.
//! - 사전 비교 전에 연속 반복 문자/음절 축약("ㅋㅋㅋㅋㅋ" → "ㅋㅋ", "hahahaha" → "haha", "wwwwww" → "ww")과
//!   이모지/기호 전용 문자열 필터링을 먼저 수행한다.
//! - 극성·상태전환 단서어(`polarity_cues`)는 어절 경계/서술어 어미 기준으로 검사해
//!   "방안", "마니아", "그만큼" 같은 일반 어휘의 거짓 양성(false positive)을 막는다.

#[derive(Debug, Clone, Copy)]
pub struct LangMemoryRules {
    pub lang: &'static str,
    /// 문자 체계별 정보 밀도를 반영한 최소 유효 글자 수 (공백·문장부호·이모지 제외)
    pub min_substantive_chars: usize,
    /// 언어별 단답 반응/추임새 사전 (반복 축약·소문자화 후 완전 일치 비교)
    pub trivial_exact: &'static [&'static str],
    /// 반복 패턴 축약 토큰 (예: "ㅋ", "ha", "w", "哈")
    pub repeat_tokens: &'static [&'static str],
    /// 어절 경계 또는 서술어 어미 기준으로 매칭할 부정·상태전환 단서어
    pub polarity_cues: &'static [&'static str],
    /// 농담·과장·역할극(가정) 신호어 (오염 방지 보조 판별용)
    pub joke_roleplay_cues: &'static [&'static str],
}

pub const RULES_KO: LangMemoryRules = LangMemoryRules {
    lang: "ko",
    min_substantive_chars: 6,
    trivial_exact: &[
        "ㅋㅋ",
        "ㅎㅎ",
        "ㅠㅠ",
        "ㅜㅜ",
        "ㅇㅇ",
        "ㄴㄴ",
        "좋아",
        "좋아요",
        "최고",
        "대박",
        "귀여워",
        "귀엽다",
        "예쁘다",
        "멋지다",
        "오오",
        "와아",
        "응응",
        "응",
        "어",
        "고마워",
        "감사",
        "화이팅",
        "파이팅",
        "잘자",
        "굿",
        "헐",
        "우와",
        "신기",
        "완전",
        "진짜",
    ],
    repeat_tokens: &["ㅋ", "ㅎ", "ㅠ", "ㅜ", "ㅇ", "오", "와", "응"],
    polarity_cues: &[
        "안 ",
        "않았",
        "않는",
        "않기로",
        "않게",
        "아니라",
        "아니다",
        "아닌",
        "못했",
        "못해",
        "못 ",
        "없어졌",
        "없다",
        "없는",
        "싫어",
        "그만뒀",
        "그만두",
        "취소됐",
        "취소했",
        "헤어졌",
        "이별",
        "사망",
        "죽었",
        "죽음",
        "떠났",
        "이사했",
        "바뀌었",
        "바꿨",
        "포기했",
        "끝났",
        "끊었",
        "중단",
    ],
    joke_roleplay_cues: &["농담", "장난", "뻥", "거짓말", "만약", "가정해", "역할극", "상황극", "컨셉", "ㅋㅋ"],
};

pub const RULES_EN: LangMemoryRules = LangMemoryRules {
    lang: "en",
    min_substantive_chars: 10,
    trivial_exact: &[
        "nice", "lol", "lmao", "rofl", "haha", "hehe", "cute", "thanks", "thx", "ty", "wow", "cool", "awesome", "great", "ok", "okay", "yes", "yeah", "yep",
        "nope", "no", "good", "omg", "aww", "yay", "same", "true", "mood", "rip", "gg", "luv", "love",
    ],
    repeat_tokens: &["ha", "he", "lo", "aw", "oo", "ee", "aa", "yy"],
    polarity_cues: &[
        "not",
        "never",
        "no longer",
        "stopped",
        "quit",
        "cancelled",
        "canceled",
        "broke up",
        "died",
        "passed away",
        "dead",
        "moved away",
        "changed",
        "hates",
        "dislikes",
        "gave up",
        "ended",
        "used to",
        "formerly",
    ],
    joke_roleplay_cues: &[
        "just kidding",
        "joking",
        "jk",
        "sarcasm",
        "pretend",
        "imagine if",
        "what if",
        "roleplay",
        "hypothetically",
    ],
};

pub const RULES_JA: LangMemoryRules = LangMemoryRules {
    lang: "ja",
    min_substantive_chars: 5,
    trivial_exact: &[
        "草",
        "ww",
        "かわいい",
        "可愛い",
        "いいね",
        "すごい",
        "やばい",
        "ありがとう",
        "おやすみ",
        "了解",
        "りょ",
        "うん",
        "最高",
        "素敵",
        "わー",
        "おお",
    ],
    repeat_tokens: &["w", "ｗ", "草", "お", "わ", "あ"],
    polarity_cues: &[
        "ない",
        "なかった",
        "やめた",
        "中止",
        "キャンセル",
        "別れた",
        "亡くなった",
        "死んだ",
        "嫌い",
        "変わった",
        "引っ越した",
        "終わった",
        "もう",
    ],
    joke_roleplay_cues: &["冗談", "うそ", "嘘", "もし", "仮に", "ごっこ", "ネタ"],
};

pub const RULES_ZH: LangMemoryRules = LangMemoryRules {
    lang: "zh",
    min_substantive_chars: 4,
    trivial_exact: &[
        "哈哈",
        "呵呵",
        "嘻嘻",
        "好可爱",
        "可爱",
        "好看",
        "厉害",
        "牛",
        "赞",
        "谢谢",
        "晚安",
        "好的",
        "嗯嗯",
        "哇",
        "绝了",
        "太棒了",
    ],
    repeat_tokens: &["哈", "呵", "嘻", "嗯", "哇", "呜", "6"],
    polarity_cues: &[
        "不再", "没有", "不是", "取消", "分手", "去世", "死了", "讨厌", "放弃", "辞职", "搬走", "改了", "结束", "曾经",
    ],
    joke_roleplay_cues: &["开玩笑", "逗你", "假设", "如果", "扮演", "玩梗"],
};

pub const ALL_LANG_RULES: &[&LangMemoryRules] = &[&RULES_KO, &RULES_EN, &RULES_JA, &RULES_ZH];

pub fn rules_for_lang(lang: &str) -> &'static LangMemoryRules {
    let l = lang.trim().to_ascii_lowercase();
    if l.starts_with("ko") {
        &RULES_KO
    } else if l.starts_with("ja") {
        &RULES_JA
    } else if l.starts_with("zh") {
        &RULES_ZH
    } else {
        &RULES_EN
    }
}

/// 유니코드 스크립트 분포로 텍스트의 주 언어를 감지한다. 중립(숫자·기호·이모지)만 있으면 `fallback_lang`을 사용한다.
pub fn detect_script_lang(text: &str, fallback_lang: &str) -> &'static str {
    let (mut hangul, mut kana, mut han, mut latin) = (0usize, 0usize, 0usize, 0usize);
    for ch in text.chars() {
        let cp = ch as u32;
        if (0xAC00..=0xD7A3).contains(&cp) || (0x3130..=0x318F).contains(&cp) || (0x1100..=0x11FF).contains(&cp) {
            hangul += 1;
        } else if (0x3040..=0x30FF).contains(&cp) || (0xFF66..=0xFF9F).contains(&cp) {
            kana += 1;
        } else if (0x4E00..=0x9FFF).contains(&cp) || (0x3400..=0x4DBF).contains(&cp) {
            han += 1;
        } else if ch.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    if hangul > 0 && hangul >= kana && hangul >= latin / 2 {
        return "ko";
    }
    if kana > 0 {
        return "ja";
    }
    if han > 0 && han >= latin / 2 {
        return if fallback_lang.to_ascii_lowercase().starts_with("ja") { "ja" } else { "zh" };
    }
    if latin > 0 {
        return "en";
    }
    rules_for_lang(fallback_lang).lang
}

/// 연속 반복 문자/음절을 최대 2회로 축약한다 ("ㅋㅋㅋㅋㅋㅋ" -> "ㅋㅋ", "hahahaha" -> "haha", "sooooo" -> "soo", "wwwwww" -> "ww").
pub fn collapse_repetitions(input: &str) -> String {
    // 1) 단일 문자 3회 이상 연속 -> 2회로 축약
    let mut single_collapsed = String::with_capacity(input.len());
    let mut prev: Option<char> = None;
    let mut run = 0usize;
    for ch in input.chars() {
        if Some(ch) == prev {
            run += 1;
            if run <= 2 {
                single_collapsed.push(ch);
            }
        } else {
            prev = Some(ch);
            run = 1;
            single_collapsed.push(ch);
        }
    }

    // 2) 2글자 음절 3회 이상 연속 -> 2회로 축약 ("hahahahaha" -> "haha", "hehehehe" -> "hehe")
    let chars: Vec<char> = single_collapsed.chars().collect();
    if chars.len() < 6 {
        return single_collapsed;
    }
    let mut out = String::with_capacity(single_collapsed.len());
    let mut i = 0usize;
    while i < chars.len() {
        if i + 3 < chars.len() && chars[i] == chars[i + 2] && chars[i + 1] == chars[i + 3] {
            let a = chars[i];
            let b = chars[i + 1];
            let mut reps = 0usize;
            while i + 1 < chars.len() && chars[i] == a && chars[i + 1] == b {
                reps += 1;
                i += 2;
            }
            for _ in 0..reps.min(2) {
                out.push(a);
                out.push(b);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// SNS·짧은 반응 텍스트가 기억할 사실 없는 단순 추임새인지 언어별 규칙으로 판별한다.
pub fn is_trivial_text(text: &str, fallback_lang: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lang = detect_script_lang(trimmed, fallback_lang);
    let rules = rules_for_lang(lang);

    // 알파벳/숫자/한글/한자/가나만 남긴 뒤 소문자화 + 반복 축약
    let cleaned_raw: String = trimmed.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    if cleaned_raw.is_empty() {
        // 이모지·문장부호 전용 문자열
        return true;
    }
    let collapsed = collapse_repetitions(&cleaned_raw);

    // 언어별 단답 사전 완전 일치 (반복 축약 후 비교하므로 "ㅋㅋㅋㅋㅋㅋㅋㅋ", "hahahahaha", "wwwwwwwww" 모두 차단)
    if rules.trivial_exact.iter().any(|r| collapsed == *r || cleaned_raw == *r) {
        return true;
    }
    // 공백 분리 토큰 전부가 추임새/반복 토큰으로만 이루어진 경우 ("soooo cuteee", "ㅋㅋ 대박", "lol nice")
    let tokens: Vec<String> = trimmed
        .split_whitespace()
        .map(|tok| {
            let alnum: String = tok.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            collapse_repetitions(&alnum)
        })
        .filter(|t| !t.is_empty())
        .collect();
    if !tokens.is_empty()
        && tokens.iter().all(|tok| {
            rules.trivial_exact.iter().any(|r| tok == r)
                || rules.repeat_tokens.iter().any(|rt| {
                    let rep2 = format!("{rt}{rt}");
                    tok == rt || tok == &rep2
                })
                || (lang == "en" && matches!(tok.as_str(), "so" | "soo" | "very" | "really" | "super" | "too" | "cutee" | "nicee" | "cooll"))
        })
    {
        return true;
    }

    // 문자 체계별 최소 유효 글자 수 검사 (반복 축약된 길이 기준 -> "ㅋㅋㅋㅋㅋㅋㅋ"의 9자 왜곡 방지)
    let effective_len = collapsed.chars().count();
    if effective_len < rules.min_substantive_chars {
        let has_digit = collapsed.chars().any(|c| c.is_ascii_digit());
        // 숫자+사실 표현(예: "3시", "5월")이면 최소 기준을 약간 완화
        if !has_digit || effective_len < rules.min_substantive_chars.saturating_sub(2).max(3) {
            return true;
        }
    }

    false
}

/// 어절 경계/서술어 패턴 기준으로 텍스트에 부정·상태전환 단서어가 있는지 판별한다.
/// - 영어: ASCII 단어 경계(`!is_ascii_alphanumeric`) 검사 ("nothing"이 "not"에 오탐되지 않음)
/// - 한국어: 공백 포함 접두("안 ", "못 ")는 문두 또는 공백 뒤에서만 매칭해 "방안", "마니아", "그만큼" 오탐 차단
pub fn has_polarity_cue(text: &str, fallback_lang: &str) -> bool {
    let lower = text.to_lowercase();
    let lang = detect_script_lang(&lower, fallback_lang);
    let rules = rules_for_lang(lang);

    for &cue in rules.polarity_cues {
        if lang == "en" {
            if contains_ascii_word(&lower, cue) {
                return true;
            }
        } else if lang == "ko" {
            if cue.ends_with(' ') {
                // "안 ", "못 ": 문두이거나 앞 글자가 공백/문장부호여야 함 ("방안 마련" 제외)
                if contains_boundary_prefix(&lower, cue) {
                    return true;
                }
            } else if lower.contains(cue) {
                return true;
            }
        } else if lower.contains(cue) {
            return true;
        }
    }
    false
}

fn contains_ascii_word(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let end = abs + needle.len();
        let left_ok = abs == 0 || !haystack[..abs].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric());
        let right_ok = end == haystack.len() || !haystack[end..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn contains_boundary_prefix(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let left_ok = abs == 0 || !haystack[..abs].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        if left_ok {
            return true;
        }
        start = abs + needle.len().max(1);
    }
    false
}

/// 후보 문장과 기존/삭제 문장 간 극성(부정) 또는 생사/상태 전환 불일치 여부.
/// 한쪽에만 극성/상태전환 단서어가 있으면 별개 후속 사실로 판단한다.
pub fn has_polarity_or_transition_mismatch(a: &str, b: &str) -> bool {
    let a_has = has_polarity_cue(a, "ko");
    let b_has = has_polarity_cue(b, "ko");
    a_has != b_has
}

/// 문장이 명백한 농담·가정·역할극 표현인지 보조 판별 (기억 오염 방지 테스트·필터 보조)
pub fn looks_like_joke_or_roleplay(text: &str, fallback_lang: &str) -> bool {
    let lower = text.to_lowercase();
    let lang = detect_script_lang(&lower, fallback_lang);
    let rules = rules_for_lang(lang);
    rules.joke_roleplay_cues.iter().any(|cue| {
        if lang == "en" {
            contains_ascii_word(&lower, cue)
        } else {
            lower.contains(cue)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trivial_filter_handles_multilingual_and_repetitions() {
        // 반복 축약 차단
        assert!(is_trivial_text("ㅋㅋㅋㅋㅋㅋㅋㅋㅋㅋ", "ko"));
        assert!(is_trivial_text("hahahahahahaha", "en"));
        assert!(is_trivial_text("wwwwwwwwwww", "ja"));
        assert!(is_trivial_text("哈哈哈哈哈哈", "zh"));
        assert!(is_trivial_text("sooooo cuteee", "en"));
        assert!(is_trivial_text("🔥🔥🔥!!!", "ko"));

        // 문자 체계별 짧은 사실은 통과
        assert!(!is_trivial_text("땅콩 알레르기", "ko"));
        assert!(!is_trivial_text("猫の名はタマ", "ja"));
        assert!(!is_trivial_text("我花生过敏", "zh"));
        assert!(!is_trivial_text("Saturday 3pm meeting at Gangnam", "en"));
    }

    #[test]
    fn polarity_cues_avoid_korean_and_english_false_positives() {
        // 일반 어휘 오탐 방지
        assert!(!has_polarity_cue("새로운 방안 마련을 논의했다", "ko"));
        assert!(!has_polarity_cue("커피 마니아로 유명하다", "ko"));
        assert!(!has_polarity_cue("그만큼 열심히 준비했다", "ko"));
        assert!(!has_polarity_cue("She noted the schedule carefully", "en"));

        // 실제 부정·상태 전환은 정확히 감지
        assert!(has_polarity_cue("고양이가 어제 사망했다", "ko"));
        assert!(has_polarity_cue("이제 커피를 안 마신다", "ko"));
        assert!(has_polarity_cue("약속이 취소됐다", "ko"));
        assert!(has_polarity_cue("She no longer drinks coffee", "en"));
        assert!(has_polarity_or_transition_mismatch("고양이를 키운다", "고양이가 죽었다"));
    }
}
