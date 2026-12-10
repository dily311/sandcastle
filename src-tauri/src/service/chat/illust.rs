//! 사용자 삽화 (5-O-4, ADR-041 ④): 본문의 `<illust>경로</illust>`.
//! 화면에서만 그 자리에 그림을 보이고, AI로 가는 모든 길(대화 조립·요약·메모리·연결 글·넘어가기 요약·SNS 출처)과
//! 텍스트 내보내기에서는 뗀다. `<cg>`(AI가 고르는 캐릭터 그림)와 따로다.
//! linter가 접어 둔 추론 `<think>…</think>`(M59)도 화면 전용이라 같은 길에서 같이 뗀다.

/// 화면 전용 덩어리: (여는 표시, 닫는 표시, 닫히지 않았으면 끝까지 뗄까)
const DISPLAY_ONLY: &[(&str, &str, bool)] = &[("<illust>", "</illust>", true), ("<think>", "</think>", false)];

/// 삽화 표시와 접은 추론을 뗀다 (대소문자 상관없음). 떼고 생긴 빈 줄 덩어리는 한 번의 빈 줄로
pub fn strip(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !DISPLAY_ONLY.iter().any(|(open, _, _)| lower.contains(open)) {
        return text.to_string();
    }
    let mut out = text.to_string();
    for &(open, close, to_end) in DISPLAY_ONLY {
        out = strip_one(&out, open, close, to_end);
    }
    let mut lines: Vec<&str> = vec![];
    for l in out.split('\n') {
        if l.trim().is_empty() && lines.last().is_some_and(|p: &&str| p.trim().is_empty()) {
            continue;
        }
        lines.push(l);
    }
    lines.join("\n").trim().to_string()
}

fn strip_one(text: &str, open: &str, close: &str, to_end: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(i) = lower.find(open) else {
            out.push_str(rest);
            break;
        };
        match lower[i..].find(close) {
            Some(j) => {
                out.push_str(&rest[..i]);
                rest = &rest[i + j + close.len()..];
            }
            None if to_end => {
                out.push_str(&rest[..i]);
                break;
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip;

    #[test]
    fn strips_illustrations_anywhere() {
        assert_eq!(
            strip("문을 열었다.\n\n<illust>C:/g/a.png</illust>\n\n방 안은 어두웠다."),
            "문을 열었다.\n\n방 안은 어두웠다."
        );
        assert_eq!(strip("앞 <ILLUST>x.png</Illust> 뒤"), "앞  뒤");
        assert_eq!(strip("닫히지 않음 <illust>x.png"), "닫히지 않음");
        assert_eq!(strip("<cg>smile</cg> 그대로"), "<cg>smile</cg> 그대로");
        assert_eq!(strip("없음"), "없음");
    }

    #[test]
    fn strips_folded_reasoning_only_when_closed() {
        assert_eq!(strip("<think>\n생각\n</think>\n\n본문"), "본문");
        assert_eq!(strip("<think>닫히지 않음"), "<think>닫히지 않음");
    }
}
