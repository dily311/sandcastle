//! 사용자 삽화 (5-O-4, ADR-041 ④): 본문의 `<illust>경로</illust>`.
//! 화면에서만 그 자리에 그림을 보이고, AI로 가는 모든 길(대화 조립·요약·메모리·연결 글·넘어가기 요약·SNS 출처)과
//! 텍스트 내보내기에서는 뗀다. `<cg>`(AI가 고르는 캐릭터 그림)와 따로다.

const OPEN: &str = "<illust>";
const CLOSE: &str = "</illust>";

/// 삽화 표시를 뗀다 (대소문자 상관없음). 떼고 생긴 빈 줄 덩어리는 한 번의 빈 줄로
pub fn strip(text: &str) -> String {
    if !text.to_ascii_lowercase().contains(OPEN) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(i) = lower.find(OPEN) else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..i]);
        rest = match lower[i..].find(CLOSE) {
            Some(j) => &rest[i + j + CLOSE.len()..],
            None => "",
        };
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
}
