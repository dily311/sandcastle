use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LintMode {
    Off,
    #[default]
    Report,
    Fix,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningLint {
    #[default]
    Off,
    Remove,
    Fold,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LintSetting {
    pub enabled: bool,
    pub unclosed: LintMode,
    pub repeat: LintMode,
    pub stuck: LintMode,
    pub impersonate: LintMode,
    pub banned: LintMode,
    pub banned_words: Vec<String>,
    pub straight_quotes: bool,
    pub normalize_ellipsis: bool,
    pub normalize_markdown: bool,
    pub trim_emphasis_spaces: bool,
    pub normalize_whitespace: bool,
    pub reasoning: ReasoningLint,
}

impl Default for LintSetting {
    fn default() -> Self {
        Self {
            enabled: false,
            unclosed: LintMode::Fix,
            repeat: LintMode::Fix,
            stuck: LintMode::Fix,
            impersonate: LintMode::Fix,
            banned: LintMode::Off,
            banned_words: vec![],
            straight_quotes: false,
            normalize_ellipsis: false,
            normalize_markdown: false,
            trim_emphasis_spaces: false,
            normalize_whitespace: false,
            reasoning: ReasoningLint::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub rule: String,
    pub level: String,
    pub text: String,
    pub fixed: bool,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintOutcome {
    pub content: String,
    pub findings: Vec<Finding>,
}

impl LintOutcome {
    pub fn changed(&self, original: &str) -> bool {
        self.content != original
    }
}

const PAIRED_TAGS: &[&str] = &[
    "b",
    "i",
    "u",
    "s",
    "em",
    "strong",
    "small",
    "mark",
    "sub",
    "sup",
    "code",
    "pre",
    "span",
    "div",
    "p",
    "center",
    "font",
    "a",
    "ul",
    "ol",
    "li",
    "table",
    "thead",
    "tbody",
    "tr",
    "td",
    "th",
    "details",
    "summary",
    "blockquote",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "style",
];

fn finding(rule: &str, level: &str, text: impl Into<String>, fixed: bool) -> Finding {
    Finding {
        rule: rule.into(),
        level: level.into(),
        text: text.into(),
        fixed,
        detail: None,
    }
}

fn finding_d(rule: &str, level: &str, text: impl Into<String>, fixed: bool, detail: String) -> Finding {
    Finding {
        detail: Some(detail),
        ..finding(rule, level, text, fixed)
    }
}

fn outside_fences(text: &str) -> (String, bool) {
    let mut out = String::new();
    let mut in_fence = false;
    for line in text.split('\n') {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push_str(line);
            out.push('\n');
        }
    }
    (out, in_fence)
}

fn parse_tag(s: &str) -> Option<(bool, String, usize)> {
    let rest = s.strip_prefix('<')?;
    let end = rest.find('>')?;
    if end > 300 || rest[..end].contains('<') {
        return None;
    }
    let inner = &rest[..end];
    let (closing, body) = match inner.strip_prefix('/') {
        Some(b) => (true, b),
        None => (false, inner),
    };
    if body.ends_with('/') {
        return None; // 자기 닫음
    }
    let name: String = body.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    if name.is_empty() || !body.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some((closing, name, end + 2))
}

fn scan_tags(text: &str) -> (Vec<String>, Vec<String>, String) {
    let mut stack: Vec<String> = vec![];
    let mut stray = vec![];
    let mut plain = String::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with('<') {
            if let Some((closing, name, len)) = parse_tag(rest) {
                i += len;
                if PAIRED_TAGS.contains(&name.as_str()) {
                    if !closing {
                        stack.push(name);
                    } else if let Some(pos) = stack.iter().rposition(|t| *t == name) {
                        stack.truncate(pos);
                    } else {
                        stray.push(name);
                    }
                }
                plain.push(' ');
                continue;
            }
        }
        let ch = rest.chars().next().expect("남은 글이 있음");
        plain.push(ch);
        i += ch.len_utf8();
    }
    stack.reverse();
    (stack, stray, plain)
}

fn strip_inline_code(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let parts: Vec<&str> = line.split('`').collect();
            if parts.len() < 3 {
                return line.to_string();
            }
            // 짝수 번째 조각이 코드. 짝이 안 맞는 마지막 백틱은 글로 둔다
            let pairs = (parts.len() - 1) / 2;
            let mut s = String::new();
            for (n, p) in parts.iter().enumerate() {
                if n % 2 == 0 || n > pairs * 2 {
                    s.push_str(p);
                    if n > pairs * 2 && n + 1 < parts.len() {
                        s.push('`');
                    }
                }
            }
            s
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn count_stars(text: &str) -> (usize, usize) {
    let (mut double, mut single) = (0, 0);
    for line in text.split('\n') {
        let t = line.trim_start();
        let body = t.strip_prefix("* ").unwrap_or(line);
        let b: Vec<char> = body.chars().collect();
        let mut i = 0;
        while i < b.len() {
            if b[i] == '*' {
                if i + 1 < b.len() && b[i + 1] == '*' {
                    double += 1;
                    i += 2;
                    continue;
                }
                single += 1;
            }
            i += 1;
        }
    }
    (double, single)
}

fn check_unclosed(text: &str, mode: LintMode, findings: &mut Vec<Finding>) -> String {
    let fix = mode == LintMode::Fix;
    let (outside, fence_open) = outside_fences(text);
    let (open_tags, stray, plain) = scan_tags(&outside);
    let plain = strip_inline_code(&plain);
    let mut tail = String::new();

    if fence_open {
        findings.push(finding("unclosed", "warn", "코드 블록(```)이 닫히지 않음", fix));
        if fix {
            tail.push_str("\n```");
        }
    }
    if !open_tags.is_empty() {
        findings.push(finding(
            "unclosed",
            "warn",
            format!("닫히지 않은 태그: {}", open_tags.iter().map(|t| format!("<{t}>")).collect::<Vec<_>>().join(" ")),
            fix,
        ));
        if fix {
            for t in &open_tags {
                tail.push_str(&format!("</{t}>"));
            }
        }
    }
    for t in &stray {
        findings.push(finding("unclosed", "info", format!("짝 없는 닫는 태그: </{t}>"), false));
    }
    let (double, single) = count_stars(&plain);
    if double % 2 == 1 {
        findings.push(finding("unclosed", "warn", "굵게(**)가 닫히지 않음", fix));
        if fix {
            tail.push_str("**");
        }
    }
    if single % 2 == 1 {
        findings.push(finding("unclosed", "warn", "기울임(*)이 닫히지 않음", fix));
        if fix {
            tail.push('*');
        }
    }
    let straight = plain.chars().filter(|c| *c == '"').count();
    if straight % 2 == 1 {
        findings.push(finding("unclosed", "warn", "따옴표(\")가 닫히지 않음", fix));
        if fix {
            tail.push('"');
        }
    }
    let (lo, lc) = (plain.chars().filter(|c| *c == '“').count(), plain.chars().filter(|c| *c == '”').count());
    if lo > lc {
        findings.push(finding("unclosed", "warn", "여는 따옴표(“)가 닫히지 않음", fix));
        if fix {
            tail.push('”');
        }
    }
    tail
}

fn normalize(p: &str) -> String {
    p.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn check_repeat(text: &str, mode: LintMode, findings: &mut Vec<Finding>) -> Option<String> {
    if text.contains("```") {
        return None;
    }
    let paras: Vec<&str> = text.split("\n\n").collect();
    let mut seen = std::collections::HashSet::new();
    let mut keep: Vec<&str> = vec![];
    let mut dups = 0;
    for p in &paras {
        let n = normalize(p);
        if n.chars().count() >= 20 && !seen.insert(n) {
            dups += 1;
        } else {
            keep.push(p);
        }
    }
    if dups == 0 {
        return None;
    }
    let fix = mode == LintMode::Fix;
    findings.push(finding("repeat", "warn", format!("같은 문단이 {dups}번 더 반복됨"), fix));
    fix.then(|| keep.join("\n\n"))
}

fn check_impersonate(text: &str, user_name: &str, mode: LintMode, findings: &mut Vec<Finding>) -> Option<String> {
    let name = user_name.trim();
    if name.is_empty() {
        return None;
    }
    let mut in_fence = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if t.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence {
            let t = t.trim_start_matches(['*', '_', '[']);
            if let Some(rest) = t.strip_prefix(name) {
                let rest = rest.trim_start_matches(['*', '_', ']']).trim_start();
                if rest.starts_with(':') || rest.starts_with('：') {
                    let line_no = text[..offset].matches('\n').count() + 1;
                    let fix = mode == LintMode::Fix && !text[..offset].trim().is_empty();
                    findings.push(finding("impersonate", "warn", format!("{line_no}번째 줄부터 '{name}'의 대사를 대신 씀"), fix));
                    return fix.then(|| text[..offset].trim_end().to_string());
                }
            }
        }
        offset += line.len();
    }
    None
}

fn word_spans(chars: &[char], word: &str) -> Vec<(usize, usize)> {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let w: Vec<char> = word.chars().map(low).collect();
    if w.is_empty() {
        return vec![];
    }
    let boundary = w.iter().all(|c| c.is_ascii_alphanumeric());
    let word_char = |c: char| c.is_ascii_alphanumeric();
    let mut out = vec![];
    let mut i = 0;
    while i + w.len() <= chars.len() {
        let hit = chars[i..i + w.len()].iter().map(|c| low(*c)).eq(w.iter().copied());
        let ok = hit && (!boundary || ((i == 0 || !word_char(chars[i - 1])) && (i + w.len() == chars.len() || !word_char(chars[i + w.len()]))));
        if ok {
            out.push((i, i + w.len()));
            i += w.len();
        } else {
            i += 1;
        }
    }
    out
}

fn check_banned(text: &str, words: &[String], mode: LintMode, findings: &mut Vec<Finding>) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut hits: Vec<(&str, Vec<(usize, usize)>)> = vec![];
    let mut seen = std::collections::HashSet::new();
    for w in words.iter().map(|w| w.trim()).filter(|w| !w.is_empty() && seen.insert(w.to_lowercase())) {
        let spans = word_spans(&chars, w);
        if !spans.is_empty() {
            hits.push((w, spans));
        }
    }
    if hits.is_empty() {
        return None;
    }
    let list = hits.iter().map(|(w, s)| format!("{w} ×{}", s.len())).collect::<Vec<_>>().join(", ");
    let detail = hits.iter().map(|(w, _)| *w).collect::<Vec<_>>().join("\u{1f}");
    let mut out = None;
    if mode == LintMode::Fix {
        let mut gone = vec![false; chars.len()];
        for (_, spans) in &hits {
            for (a, b) in spans {
                gone[*a..*b].iter_mut().for_each(|g| *g = true);
            }
        }
        let rest: String = chars.iter().zip(&gone).filter(|(_, g)| !**g).map(|(c, _)| *c).collect();
        if rest.trim().is_empty() {
            // 전부 지우면 빈 메시지가 됨 — 고치지 않고 표시만
            findings.push(finding_d(
                "banned",
                "warn",
                format!("금지어: {list} (모두 지우면 빈 글이라 표시만)"),
                false,
                detail,
            ));
            return None;
        }
        out = Some(rest);
    }
    findings.push(finding_d("banned", "warn", format!("금지어: {list}"), out.is_some(), detail));
    out
}

// ---------------------------------------------------------------------------
// 단어 반복 오류 (3-B-4): 모델이 같은 말을 끝없이 되풀이하는 고장. 문단이 겹치는 "반복 문단"과는 다르다
// ---------------------------------------------------------------------------

struct Tok {
    start: usize,
    end: usize,
    norm: String,
    ignorable: bool,
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = vec![];
    let (mut in_fence, mut offset) = (false, 0usize);
    for line in text.split_inclusive('\n') {
        let base = offset;
        offset += line.len();
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for tok in line.split_whitespace() {
            let start = base + (tok.as_ptr() as usize - line.as_ptr() as usize);
            let norm = tok.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            let first = norm.chars().next();
            let ignorable =
                tok.contains('<') || tok.contains('>') || !norm.chars().any(char::is_alphabetic) || first.is_some_and(|f| norm.chars().all(|c| c == f));
            out.push(Tok {
                start,
                end: start + tok.len(),
                norm,
                ignorable,
            });
        }
    }
    out
}

#[derive(Debug, Clone)]
struct Run {
    start: usize,
    end: usize,

    keep_end: usize,
    unit: String,
    count: usize,
}

fn token_runs(toks: &[Tok], low: bool) -> Vec<Run> {
    let (min1, minn) = if low { (6, 4) } else { (8, 5) };
    let mut taken = vec![false; toks.len()];
    let mut runs = vec![];
    for n in 1..=4usize {
        let min = if n == 1 { min1 } else { minn };
        let mut i = 0;
        while i + n <= toks.len() {
            let unit = &toks[i..i + n];
            let valid = !taken[i] && unit.iter().all(|t| !t.ignorable) && (n > 1 || unit[0].norm.chars().count() >= 2);
            if !valid {
                i += 1;
                continue;
            }
            let mut j = i + n;
            while j + n <= toks.len() && !taken[j] && toks[j..j + n].iter().zip(unit).all(|(a, b)| a.norm == b.norm) {
                j += n;
            }
            let count = (j - i) / n;
            if count >= min {
                taken[i..j].iter_mut().for_each(|t| *t = true);
                runs.push(Run {
                    start: unit[0].start,
                    end: toks[j - 1].end,
                    keep_end: toks[i + 2 * n - 1].end,
                    unit: unit.iter().map(|t| t.norm.as_str()).collect::<Vec<_>>().join(" "),
                    count,
                });
                i = j;
            } else {
                i += 1;
            }
        }
    }
    runs
}

fn sentence_runs(text: &str) -> Vec<Run> {
    if text.contains("```") {
        return vec![];
    }
    let mut sents: Vec<(usize, usize, String)> = vec![];
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if matches!(c, '.' | '!' | '?' | '。' | '…' | '\n') {
            let end = i + c.len_utf8();
            sents.push((start, end, text[start..end].split_whitespace().collect::<Vec<_>>().join(" ")));
            start = end;
        }
    }
    let mut runs = vec![];
    let mut i = 0;
    while i < sents.len() {
        let norm = &sents[i].2;
        if norm.chars().filter(|c| c.is_alphanumeric()).count() < 6 {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < sents.len() && sents[j].2 == *norm {
            j += 1;
        }
        if j - i >= 3 {
            runs.push(Run {
                start: sents[i].0,
                end: sents[j - 1].1,
                keep_end: sents[i + 1].1,
                unit: norm.clone(),
                count: j - i,
            });
            i = j;
        } else {
            i += 1;
        }
    }
    runs
}

fn char_runs(text: &str, low: bool) -> Vec<Run> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let byte = |i: usize| if i < n { chars[i].0 } else { text.len() };
    let (min_count, min_len) = if low { (7, 28) } else { (10, 40) };
    let mut runs = vec![];
    let mut i = 0;
    while i < n {
        let mut found = None;
        for l in 2..=10usize {
            if i + 2 * l > n || chars[i].1 != chars[i + l].1 {
                continue;
            }
            let unit: Vec<char> = chars[i..i + l].iter().map(|c| c.1).collect();
            let distinct = unit.iter().collect::<std::collections::HashSet<_>>().len();
            if distinct < 2 || !unit.iter().any(|c| c.is_alphanumeric()) || unit.iter().any(|c| matches!(c, '<' | '>')) {
                continue;
            }
            let mut k = 1;
            while i + (k + 1) * l <= n && chars[i + k * l..i + (k + 1) * l].iter().map(|c| c.1).eq(unit.iter().copied()) {
                k += 1;
            }
            if k >= min_count && k * l >= min_len {
                found = Some((l, k, unit.iter().collect::<String>()));
                break;
            }
        }
        match found {
            Some((l, k, unit)) => {
                runs.push(Run {
                    start: byte(i),
                    end: byte(i + k * l),
                    keep_end: byte(i + 2 * l),
                    unit,
                    count: k,
                });
                i += k * l;
            }
            None => i += 1,
        }
    }
    runs
}

fn find_stuck(text: &str, low: bool) -> Vec<Run> {
    fn merge(mut runs: Vec<Run>) -> Vec<Run> {
        runs.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
        let mut kept: Vec<Run> = vec![];
        for r in runs {
            if kept.last().is_none_or(|l| r.start >= l.end) {
                kept.push(r);
            }
        }
        kept
    }
    // 낱말·문장 단위를 먼저 (띄어쓰기 바로 앞 공백까지 끌어들이는 글자 단위보다 정확한 단위). 글자 단위는 그 밖에서만
    let mut kept = merge(token_runs(&tokenize(text), low).into_iter().chain(sentence_runs(text)).collect());
    let extra: Vec<Run> = char_runs(text, low)
        .into_iter()
        .filter(|c| kept.iter().all(|k| c.end <= k.start || c.start >= k.end))
        .collect();
    kept.extend(extra);
    merge(kept)
}

fn check_stuck(text: &str, mode: LintMode, hit_limit: bool, findings: &mut Vec<Finding>) -> Option<String> {
    let runs = find_stuck(text, hit_limit);
    let first = runs.first()?;
    let unit: String = first.unit.chars().take(20).collect();
    let mut out = text.to_string();
    for r in runs.iter().rev() {
        out.replace_range(r.keep_end..r.end, "");
    }
    let fixed = mode == LintMode::Fix && !out.trim().is_empty();
    let more = if runs.len() > 1 {
        format!(" 외 {}곳", runs.len() - 1)
    } else {
        String::new()
    };
    findings.push(finding_d(
        "stuck",
        "warn",
        format!("같은 말 '{unit}'이(가) {}번 연달아 반복됨{more}", first.count),
        fixed,
        unit,
    ));
    fixed.then_some(out)
}

// ---------------------------------------------------------------------------
// 문장부호·마크다운·공백 정규화 (Obsidian Linter 스타일, 보호 구간 제외)
// ---------------------------------------------------------------------------

fn html_tag_len(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('<')?;
    let end = rest.find('>')?;
    if end == 0 || end > 300 || rest[..end].contains('<') {
        return None;
    }
    let inner = &rest[..end];
    let body = inner.strip_prefix('/').unwrap_or(inner);
    if !body.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(end + 2)
}

fn url_len(s: &str) -> Option<usize> {
    if !(s.starts_with("http://") || s.starts_with("https://")) {
        return None;
    }
    let end = s
        .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\''))
        .unwrap_or(s.len());
    (end > 8).then_some(end)
}

fn transform_outside_fences(text: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut buf = String::new();
    let mut in_fence = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            if !in_fence && !buf.is_empty() {
                out.push_str(&f(&buf));
                buf.clear();
            }
            in_fence = !in_fence;
            out.push_str(line);
        } else if in_fence {
            out.push_str(line);
        } else {
            buf.push_str(line);
        }
    }
    if !buf.is_empty() {
        out.push_str(&f(&buf));
    }
    out
}

fn transform_inline_plain(line: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(line.len());
    let mut plain_start = 0;
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let protected = if let Some(after) = rest.strip_prefix('`') {
            after.find('`').map(|rel| rel + 2)
        } else if rest.starts_with('<') {
            html_tag_len(rest)
        } else if rest.starts_with("http://") || rest.starts_with("https://") {
            url_len(rest)
        } else {
            None
        };
        if let Some(len) = protected {
            if plain_start < i {
                out.push_str(&f(&line[plain_start..i]));
            }
            out.push_str(&line[i..i + len]);
            i += len;
            plain_start = i;
        } else {
            let ch = rest.chars().next().expect("남은 글이 있음");
            i += ch.len_utf8();
        }
    }
    if plain_start < line.len() {
        out.push_str(&f(&line[plain_start..]));
    }
    out
}

fn map_plain_lines(text: &str, mut f: impl FnMut(&str) -> String) -> String {
    transform_outside_fences(text, |chunk| {
        let mut out = String::with_capacity(chunk.len());
        for line in chunk.split_inclusive('\n') {
            let (body, nl) = match line.strip_suffix('\n') {
                Some(b) => (b, "\n"),
                None => (line, ""),
            };
            out.push_str(&transform_inline_plain(body, &mut f));
            out.push_str(nl);
        }
        out
    })
}

fn fix_straight_quotes(text: &str, findings: &mut Vec<Finding>) -> String {
    let out = map_plain_lines(text, |seg| {
        let mut s = String::with_capacity(seg.len());
        for ch in seg.chars() {
            match ch {
                '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' | '\u{2036}' | '\u{FF02}' => s.push('"'),
                '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' | '\u{2035}' | '\u{FF07}' => s.push('\''),
                _ => s.push(ch),
            }
        }
        s
    });
    if out != text {
        findings.push(finding("straightQuotes", "info", "따옴표를 직선 따옴표로 통일함", true));
    }
    out
}

fn fix_ellipsis(text: &str, findings: &mut Vec<Finding>) -> String {
    let out = map_plain_lines(text, |seg| {
        let chars: Vec<char> = seg.chars().collect();
        let mut s = String::with_capacity(seg.len());
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '.' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] == '.' {
                    j += 1;
                }
                if j - i >= 3 {
                    s.push('…');
                } else {
                    for &c in &chars[i..j] {
                        s.push(c);
                    }
                }
                i = j;
            } else if chars[i] == '…' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] == '…' {
                    j += 1;
                }
                s.push('…');
                i = j;
            } else {
                s.push(chars[i]);
                i += 1;
            }
        }
        s
    });
    if out != text {
        findings.push(finding("normalizeEllipsis", "info", "말줄임표를 …로 통일함", true));
    }
    out
}

fn normalize_underscore_emphasis(seg: &str) -> String {
    let chars: Vec<char> = seg.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(seg.len());
    let mut i = 0;
    while i < n {
        if chars[i] == '_' {
            let dbl = i + 1 < n && chars[i + 1] == '_';
            let width = if dbl { 2 } else { 1 };
            let prev_ok = i == 0 || (!chars[i - 1].is_alphanumeric() && chars[i - 1] != '_');
            let next_ok = i + width < n && !chars[i + width].is_whitespace() && chars[i + width] != '_';
            if prev_ok && next_ok {
                let mut k = i + width;
                let mut found = None;
                while k + width <= n {
                    let is_delim = if dbl {
                        chars[k] == '_' && chars[k + 1] == '_'
                    } else {
                        chars[k] == '_' && (k + 1 == n || chars[k + 1] != '_')
                    };
                    if is_delim {
                        let before_ok = !chars[k - 1].is_whitespace() && chars[k - 1] != '_';
                        let after_ok = k + width == n || (!chars[k + width].is_alphanumeric() && chars[k + width] != '_');
                        if before_ok && after_ok && k > i + width {
                            found = Some(k);
                            break;
                        }
                    }
                    k += 1;
                }
                if let Some(end) = found {
                    if dbl {
                        out.push_str("**");
                    } else {
                        out.push('*');
                    }
                    for &c in &chars[i + width..end] {
                        out.push(c);
                    }
                    if dbl {
                        out.push_str("**");
                    } else {
                        out.push('*');
                    }
                    i = end + width;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_alt_hr(trimmed: &str) -> bool {
    let mut star = 0usize;
    let mut under = 0usize;
    for ch in trimmed.chars() {
        match ch {
            '*' => star += 1,
            '_' => under += 1,
            ' ' | '\t' => {}
            _ => return false,
        }
    }
    (star >= 3 && under == 0) || (under >= 3 && star == 0)
}

fn fix_markdown(text: &str, findings: &mut Vec<Finding>) -> String {
    let out = transform_outside_fences(text, |chunk| {
        let mut out = String::with_capacity(chunk.len());
        for line in chunk.split_inclusive('\n') {
            let (body, nl) = match line.strip_suffix('\n') {
                Some(b) => (b, "\n"),
                None => (line, ""),
            };
            let trimmed = body.trim();
            if is_alt_hr(trimmed) {
                out.push_str("---");
                out.push_str(nl);
                continue;
            }
            let indent_len = body.len() - body.trim_start_matches([' ', '\t']).len();
            let indent = &body[..indent_len];
            let rest = &body[indent_len..];
            let (prefix, content_part) = if let Some(after) = rest.strip_prefix("* ").or_else(|| rest.strip_prefix("+ ")) {
                (format!("{indent}- "), after)
            } else if rest.starts_with("##") {
                let hashes = rest.bytes().take_while(|&b| b == b'#').count();
                let after = &rest[hashes..];
                if (2..=6).contains(&hashes) && !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
                    (format!("{indent}{} ", &rest[..hashes]), after)
                } else {
                    (indent.to_string(), rest)
                }
            } else {
                (indent.to_string(), rest)
            };
            out.push_str(&prefix);
            out.push_str(&transform_inline_plain(content_part, normalize_underscore_emphasis));
            out.push_str(nl);
        }
        out
    });
    if out != text {
        findings.push(finding("normalizeMarkdown", "info", "마크다운 문법을 통일함", true));
    }
    out
}

fn trim_star_spaces_in_seg(seg: &str) -> String {
    let chars: Vec<char> = seg.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(seg.len());
    let mut i = 0;
    while i < n {
        if chars[i] == '*' {
            let mut stars = 0;
            while i + stars < n && chars[i + stars] == '*' {
                stars += 1;
            }
            if stars == 1 || stars == 2 {
                // `2 * 3 * 4` 같은 수식은 건드리지 않음
                let prev_digit = i > 0 && chars[i - 1].is_ascii_digit() || (i >= 2 && chars[i - 1] == ' ' && chars[i - 2].is_ascii_digit());
                if !prev_digit {
                    let mut k = i + stars;
                    let mut found = None;
                    while k + stars <= n {
                        if chars[k] == '*' {
                            let mut close_stars = 0;
                            while k + close_stars < n && chars[k + close_stars] == '*' {
                                close_stars += 1;
                            }
                            if close_stars == stars {
                                found = Some(k);
                                break;
                            }
                            k += close_stars;
                            continue;
                        }
                        k += 1;
                    }
                    if let Some(end) = found {
                        let inner: String = chars[i + stars..end].iter().collect();
                        let trimmed = inner.trim_matches([' ', '\t']);
                        let after_digit = (end + stars < n && chars[end + stars].is_ascii_digit())
                            || (end + stars + 1 < n && chars[end + stars] == ' ' && chars[end + stars + 1].is_ascii_digit());
                        if !trimmed.is_empty() && trimmed.len() < inner.len() && !after_digit {
                            for _ in 0..stars {
                                out.push('*');
                            }
                            out.push_str(trimmed);
                            for _ in 0..stars {
                                out.push('*');
                            }
                            i = end + stars;
                            continue;
                        }
                    }
                }
            }
            for _ in 0..stars {
                out.push('*');
            }
            i += stars;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn single_star_runs(text: &str) -> usize {
    text.split(|c| c != '*').filter(|run| run.len() == 1).count()
}

fn fix_emphasis_spaces(text: &str, findings: &mut Vec<Finding>) -> String {
    let out = transform_outside_fences(text, |chunk| {
        let mut out = String::with_capacity(chunk.len());
        for line in chunk.split_inclusive('\n') {
            let (body, nl) = match line.strip_suffix('\n') {
                Some(b) => (b, "\n"),
                None => (line, ""),
            };
            let indent_len = body.len() - body.trim_start_matches([' ', '\t']).len();
            let rest = &body[indent_len..];
            // 줄 머리 목록 기호(`* `, `- `, `+ `)는 보존. 단 `* 안녕 * …`처럼 뒤에 짝 없는 `*`가 있으면 강조의 여는 기호
            let star_list = rest.starts_with("* ") && single_star_runs(&rest[2..]).is_multiple_of(2);
            let list_prefix_len = if star_list || rest.starts_with("- ") || rest.starts_with("+ ") {
                indent_len + 2
            } else {
                0
            };
            out.push_str(&body[..list_prefix_len]);
            out.push_str(&transform_inline_plain(&body[list_prefix_len..], trim_star_spaces_in_seg));
            out.push_str(nl);
        }
        out
    });
    if out != text {
        findings.push(finding("trimEmphasisSpaces", "info", "강조 기호 안쪽 공백을 제거함", true));
    }
    out
}

fn fix_whitespace(text: &str, findings: &mut Vec<Finding>) -> String {
    let out = transform_outside_fences(text, |chunk| {
        let mut trimmed_lines = String::with_capacity(chunk.len());
        for line in chunk.split_inclusive('\n') {
            match line.strip_suffix('\n') {
                Some(b) => {
                    trimmed_lines.push_str(b.trim_end_matches([' ', '\t']));
                    trimmed_lines.push('\n');
                }
                None => trimmed_lines.push_str(line.trim_end_matches([' ', '\t'])),
            }
        }
        let mut collapsed = String::with_capacity(trimmed_lines.len());
        let mut nl_run = 0usize;
        for ch in trimmed_lines.chars() {
            if ch == '\n' {
                nl_run += 1;
                if nl_run <= 2 {
                    collapsed.push('\n');
                }
            } else {
                nl_run = 0;
                collapsed.push(ch);
            }
        }
        collapsed
    });
    if out != text {
        findings.push(finding("normalizeWhitespace", "info", "줄 끝 공백과 연속 빈 줄을 정리함", true));
    }
    out
}

const REASONING_TAGS: &[&str] = &["thinking", "think", "reasoning"];

fn fence_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut open: Option<usize> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            match open.take() {
                Some(s) => out.push((s, at + line.len())),
                None => open = Some(at),
            }
        }
        at += line.len();
    }
    if let Some(s) = open {
        out.push((s, text.len()));
    }
    out
}

fn reasoning_open_at(lower: &str, at: usize) -> Option<(&'static str, usize)> {
    let rest = &lower[at..];
    for tag in REASONING_TAGS {
        let Some(after) = rest.strip_prefix('<').and_then(|r| r.strip_prefix(tag)) else {
            continue;
        };
        let next = after.chars().next()?;
        if next == '>' || next.is_whitespace() {
            let close = after.find('>')?;
            return Some((tag, at + 1 + tag.len() + close + 1));
        }
    }
    None
}

fn reasoning_spans(text: &str) -> Vec<(usize, usize, usize, usize)> {
    let lower = text.to_ascii_lowercase();
    if !REASONING_TAGS
        .iter()
        .any(|t| lower.contains(&format!("</{t}>")) || lower.contains(&format!("<{t}")))
    {
        return vec![];
    }
    let fences = fence_ranges(text);
    let in_fence = |i: usize| fences.iter().any(|&(a, b)| i >= a && i < b);
    let mut spans = vec![];
    let mut pos = 0;
    // 여는 태그 없이 앞에서 닫는 태그로 끝나는 추론 (일부 모델은 여는 태그를 빼고 보냄)
    let first_open = (0..lower.len()).find(|&i| lower.as_bytes()[i] == b'<' && !in_fence(i) && reasoning_open_at(&lower, i).is_some());
    for tag in REASONING_TAGS {
        let close = format!("</{tag}>");
        if let Some(c) = lower.find(&close) {
            if !in_fence(c) && first_open.is_none_or(|o| c < o) && !text[..c].trim().is_empty() {
                spans.push((0, c + close.len(), 0, c));
                pos = c + close.len();
                break;
            }
        }
    }
    while let Some(rel) = lower[pos..].find('<') {
        let i = pos + rel;
        if in_fence(i) {
            pos = i + 1;
            continue;
        }
        let Some((tag, inner_start)) = reasoning_open_at(&lower, i) else {
            pos = i + 1;
            continue;
        };
        let close = format!("</{tag}>");
        let Some(c) = lower[inner_start..].find(&close).map(|c| inner_start + c) else {
            break;
        };
        spans.push((i, c + close.len(), inner_start, c));
        pos = c + close.len();
    }
    spans
}

fn fix_reasoning(text: &str, mode: ReasoningLint, findings: &mut Vec<Finding>) -> String {
    if mode == ReasoningLint::Off {
        return text.to_string();
    }
    let spans = reasoning_spans(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for &(start, end, inner_start, inner_end) in &spans {
        out.push_str(&text[at..start]);
        let mut next = end;
        if mode == ReasoningLint::Fold {
            let inner = text[inner_start..inner_end].trim();
            if !inner.is_empty() {
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
                }
                out.push_str("<think>\n");
                out.push_str(inner);
                out.push_str("\n</think>\n\n");
            }
        }
        // 덩어리 뒤의 빈 줄은 같이 뗀다
        while let Some(c) = text[next..].chars().next().filter(|c| c.is_whitespace()) {
            next += c.len_utf8();
        }
        at = next;
    }
    out.push_str(&text[at..]);
    let out = out.trim().to_string();
    let n = spans.len();
    if mode == ReasoningLint::Remove && out.is_empty() {
        findings.push(finding("reasoning", "warn", "응답이 추론뿐이라 지우지 않음", false));
        return text.to_string();
    }
    if out == text {
        return out;
    }
    let msg = if mode == ReasoningLint::Remove {
        format!("추론 {n}곳을 지움")
    } else {
        format!("추론 {n}곳을 접음")
    };
    findings.push(finding("reasoning", "info", msg, true));
    out
}

pub fn settings(store: &story::Store) -> story::Result<LintSetting> {
    Ok(store
        .app_setting()?
        .and_then(|root| serde_json::from_value(root["lint"].clone()).ok())
        .unwrap_or_default())
}

pub fn apply(store: &story::Store, text: String, user: &str) -> story::Result<(String, Option<serde_json::Value>)> {
    let settings = settings(store)?;
    if !settings.enabled {
        return Ok((text, None));
    }
    let outcome = run(&text, user, &settings);
    let meta = meta_of(&text, &outcome);
    Ok((outcome.content, meta))
}

pub fn run(text: &str, user_name: &str, s: &LintSetting) -> LintOutcome {
    run_with(text, user_name, s, false)
}

pub fn run_with(text: &str, user_name: &str, s: &LintSetting, hit_limit: bool) -> LintOutcome {
    let mut findings = vec![];
    let mut content = text.to_string();
    // 글이 바뀌는 규칙을 먼저, 닫기는 다른 고침이 끝난 뒤에 (잘라 낸 글 기준으로 닫아야 하므로).
    // 표시만(Report) 모드는 제거되어 Fix일 때만 동작한다.
    // 추론은 맨 먼저 (추론 속 글이 다른 규칙에 걸리지 않게)
    content = fix_reasoning(&content, s.reasoning, &mut findings);
    if s.impersonate == LintMode::Fix {
        if let Some(c) = check_impersonate(&content, user_name, s.impersonate, &mut findings) {
            content = c;
        }
    }
    if s.stuck == LintMode::Fix {
        if let Some(c) = check_stuck(&content, s.stuck, hit_limit, &mut findings) {
            content = c;
        }
    }
    if s.repeat == LintMode::Fix {
        if let Some(c) = check_repeat(&content, s.repeat, &mut findings) {
            content = c;
        }
    }
    if s.banned == LintMode::Fix {
        if let Some(c) = check_banned(&content, &s.banned_words, s.banned, &mut findings) {
            content = c;
        }
    }
    // 문장부호·마크다운·공백 정규화 (unclosed 닫기보다 먼저 수행)
    if s.straight_quotes {
        content = fix_straight_quotes(&content, &mut findings);
    }
    if s.normalize_ellipsis {
        content = fix_ellipsis(&content, &mut findings);
    }
    if s.normalize_markdown {
        content = fix_markdown(&content, &mut findings);
    }
    if s.trim_emphasis_spaces {
        content = fix_emphasis_spaces(&content, &mut findings);
    }
    if s.normalize_whitespace {
        content = fix_whitespace(&content, &mut findings);
    }
    if s.unclosed == LintMode::Fix {
        let tail = check_unclosed(&content, s.unclosed, &mut findings);
        content.push_str(&tail);
    }
    LintOutcome { content, findings }
}

pub fn meta_of(original: &str, o: &LintOutcome) -> Option<serde_json::Value> {
    if !o.changed(original) {
        return None;
    }
    let fixed_rules: Vec<&str> = {
        let mut v: Vec<&str> = o.findings.iter().filter(|f| f.fixed).map(|f| f.rule.as_str()).collect();
        v.dedup();
        v
    };
    Some(serde_json::json!({
        "original": Some(original),
        "content": o.content,
        "findings": o.findings,
        "fixedRules": fixed_rules,
        "at": chrono::Utc::now().timestamp_millis(),
    }))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn only(f: impl Fn(&mut LintSetting)) -> LintSetting {
        let mut s = LintSetting {
            unclosed: LintMode::Off,
            repeat: LintMode::Off,
            impersonate: LintMode::Off,
            banned: LintMode::Off,

            ..Default::default()
        };
        f(&mut s);
        s
    }
    fn rules(o: &LintOutcome) -> Vec<&str> {
        o.findings.iter().map(|f| f.rule.as_str()).collect()
    }

    #[test]
    fn reasoning_is_removed_or_folded() {
        let t = "<think>\n사용자는 인사를 했다. 답해야 한다.\n</think>\n\n\"안녕!\" *손을 흔든다.*";
        let off = run(t, "나", &only(|_| {}));
        assert_eq!(off.content, t);
        let o = run(t, "나", &only(|s| s.reasoning = ReasoningLint::Remove));
        assert_eq!(o.content, "\"안녕!\" *손을 흔든다.*");
        assert_eq!(rules(&o), vec!["reasoning"]);
        let o = run(t, "나", &only(|s| s.reasoning = ReasoningLint::Fold));
        assert_eq!(o.content, t, "이미 접힌 모양이면 그대로");
        assert!(o.findings.is_empty());
        // 다른 태그 이름·대소문자는 <think>로 맞춘다
        let o = run("앞 글\n<Thinking>생각</Thinking>\n뒤 글", "나", &only(|s| s.reasoning = ReasoningLint::Fold));
        assert_eq!(o.content, "앞 글\n\n<think>\n생각\n</think>\n\n뒤 글");
    }

    #[test]
    fn reasoning_without_open_tag_and_edge_cases() {
        let s = only(|s| s.reasoning = ReasoningLint::Remove);
        assert_eq!(run("생각 중...\n</think>\n본문", "나", &s).content, "본문");
        // 코드 블록 안·닫히지 않은 태그는 그대로
        let t = "```\n<think>코드</think>\n```\n<think>닫히지 않음";
        assert_eq!(run(t, "나", &s).content, t);
        // 추론뿐이면 지우지 않음
        let o = run("<think>생각만</think>", "나", &s);
        assert_eq!((o.content.as_str(), o.findings[0].fixed), ("<think>생각만</think>", false));
        // 여러 덩어리
        assert_eq!(run("<think>a</think>가<reasoning>b</reasoning>나", "나", &s).content, "가나");
        // <thinker> 같은 다른 태그는 아님
        assert_eq!(run("<thinker>x</thinker>", "나", &s).content, "<thinker>x</thinker>");
    }

    #[test]
    fn clean_text_passes_untouched() {
        let all = LintSetting {
            unclosed: LintMode::Fix,
            repeat: LintMode::Fix,
            impersonate: LintMode::Fix,
            ..Default::default()
        };
        let t = "\"안녕.\" *웃으며 손을 흔든다.*\n\n**중요**한 `a*b` 이야기.\n\n```\nlet x = \"a;\n```\n\n<b>굵게</b><br>끝";
        let o = run(t, "나", &all);
        assert!(o.findings.is_empty(), "{:?}", o.findings);
        assert_eq!(o.content, t);
    }

    #[test]
    fn unclosed_markup_is_closed_when_enabled_and_ignored_when_report() {
        let s = only(|s| s.unclosed = LintMode::Report);
        let o = run("<div><b>굵게 \"말하다 *웃음 **강조", "나", &s);
        assert!(o.findings.is_empty() && o.content == "<div><b>굵게 \"말하다 *웃음 **강조");

        let s = only(|s| s.unclosed = LintMode::Fix);
        let o = run("<div><b>굵게 \"말하다 *웃음 **강조", "나", &s);
        assert_eq!(rules(&o).len(), 4, "{:?}", o.findings);
        assert!(o.findings.iter().all(|f| f.fixed));
        assert_eq!(o.content, "<div><b>굵게 \"말하다 *웃음 **강조</b></div>***\"", "{}", o.content);
        // 고친 글을 다시 검사하면 깨끗하다
        assert!(run(&o.content, "나", &s).findings.is_empty(), "{:?}", run(&o.content, "나", &s).findings);

        let o = run("앞\n```js\nlet a = 1;", "나", &s);
        assert_eq!(o.content, "앞\n```js\nlet a = 1;\n```");
    }

    #[test]
    fn code_html_attributes_lists_and_apps_tags_are_not_false_positives() {
        let s = only(|s| s.unclosed = LintMode::Fix);
        let t = "<div class=\"box\">\n* 항목 하나\n* 항목 둘\n</div>\n`\"` 는 따옴표\n<cg>smile</cg> <image>x</image>\n```\n<div> * \"\n```";
        let o = run(t, "나", &s);
        assert!(o.findings.is_empty(), "{:?}", o.findings);
        // 짝 없는 닫는 태그는 알리기만
        let o = run("끝</b>", "나", &s);
        assert_eq!((o.findings.len(), o.findings[0].fixed, o.content.as_str()), (1, false, "끝</b>"));
    }

    #[test]
    fn repeated_paragraphs() {
        let p = "같은 문장이 그대로 두 번 나오는 긴 문단입니다.";
        let t = format!("{p}\n\n다른 이야기.\n\n{p}");
        let o = run(&t, "나", &only(|s| s.repeat = LintMode::Report));
        assert_eq!((o.findings.len(), o.content.as_str()), (0, t.as_str()));
        let o = run(&t, "나", &only(|s| s.repeat = LintMode::Fix));
        assert_eq!(o.content, format!("{p}\n\n다른 이야기."));
        // 짧은 문단("네.")은 반복해도 센다 하지 않음
        assert!(run("네.\n\n네.", "나", &only(|s| s.repeat = LintMode::Fix)).findings.is_empty());
    }

    #[test]
    fn impersonation_is_cut_from_that_line() {
        let t = "민지가 웃었다.\n\n**나**: 그래, 가자.\n민지: 좋아.";
        let o = run(t, "나", &only(|s| s.impersonate = LintMode::Report));
        assert_eq!((o.findings.len(), o.content.as_str()), (0, t));
        let o = run(t, "나", &only(|s| s.impersonate = LintMode::Fix));
        assert!(o.findings[0].text.contains("3번째"));
        assert_eq!(o.content, "민지가 웃었다.");
        // 첫 줄부터면 비게 되므로 고치지 않음
        let o = run("나: 안녕", "나", &only(|s| s.impersonate = LintMode::Fix));
        assert_eq!((o.content.as_str(), o.findings[0].fixed), ("나: 안녕", false));
        // 이름이 다른 말머리·이름이 빈 경우
        assert!(run("나비: 안녕\n나는 간다", "나", &only(|s| s.impersonate = LintMode::Fix)).findings.is_empty());
        assert!(run("나: 안녕", "", &only(|s| s.impersonate = LintMode::Fix)).findings.is_empty());
    }

    #[test]
    fn banned_words_case_insensitive() {
        let s = |m| {
            only(|s| {
                s.banned = m;
                s.banned_words = vec!["AI".into(), " ".into(), "죄송".into()];
            })
        };
        let o = run("저는 ai라서 Ai처럼, 죄송합니다.", "나", &s(LintMode::Report));
        assert!(o.findings.is_empty());
        let o = run("저는 ai라서 Ai처럼, 죄송합니다.", "나", &s(LintMode::Fix));
        assert_eq!(o.findings.len(), 1);
        assert!(
            o.findings[0].text.contains("AI ×2") && o.findings[0].text.contains("죄송 ×1"),
            "{}",
            o.findings[0].text
        );
        assert_eq!(o.content, "저는 라서 처럼, 합니다.");
        // 전부 지워지면 고치지 않음
        let o = run("죄송", "나", &s(LintMode::Fix));
        assert_eq!((o.content.as_str(), o.findings[0].fixed), ("죄송", false));
        assert!(meta_of("죄송", &o).is_none());
    }

    #[test]
    fn fixes_compose_and_original_is_the_callers_to_keep() {
        let s = LintSetting {
            unclosed: LintMode::Fix,
            repeat: LintMode::Fix,
            impersonate: LintMode::Fix,
            ..Default::default()
        };
        let p = "반복되는 긴 문단이 여기에 한 번 더 나옵니다 정말로.";
        let t = format!("{p}\n\n{p}\n\n*웃었다\n나: 내 대사");
        let o = run(&t, "나", &s);
        assert_eq!(o.content, format!("{p}\n\n*웃었다*"));
        assert!(o.changed(&t) && o.findings.iter().all(|f| f.fixed));
    }
}

#[cfg(test)]
mod stuck_tests {
    use super::*;

    fn only_stuck(mode: LintMode) -> LintSetting {
        LintSetting {
            unclosed: LintMode::Off,
            repeat: LintMode::Off,
            stuck: mode,
            impersonate: LintMode::Off,
            banned: LintMode::Off,

            ..Default::default()
        }
    }
    fn stuck(text: &str) -> Vec<Finding> {
        run(text, "나", &only_stuck(LintMode::Fix)).findings
    }

    #[test]
    fn natural_repetition_is_not_a_loop() {
        for t in [
            "ㅋㅋㅋㅋㅋㅋㅋㅋㅋㅋㅋㅋ",
            "하하하하하하하하하하하하",
            "…………………………………………",
            "쿵쿵쿵쿵쿵쿵쿵쿵쿵쿵",
            "가자, 가자, 가자, 가자",
            "1. 항목\n2. 항목\n3. 항목\n4. 항목\n5. 항목\n6. 항목\n7. 항목\n8. 항목\n9. 항목",
            "아니, 아니야. 아니, 아니야.",
            "<br><br><br><br><br><br><br><br><br><br>",
            "```\n그래서 그래서 그래서 그래서 그래서 그래서 그래서 그래서 그래서 그래서\n```",
            "똑똑 똑똑 똑똑 똑똑 똑똑 똑똑", // 단어 하나가 아니라 같은 낱말 6번 — 8번 미만
        ] {
            assert!(stuck(t).is_empty(), "{t}: {:?}", stuck(t));
        }
    }

    #[test]
    fn degenerate_loops_are_caught_and_collapsed_to_two() {
        let f = stuck(&format!("그가 말했다. {}", "그래서 ".repeat(10)));
        assert_eq!((f.len(), f[0].rule.as_str(), f[0].detail.as_deref()), (1, "stuck", Some("그래서")), "{f:?}");
        assert!(f[0].text.contains("10번"));
        let two = stuck(&"아니 그래도 ".repeat(6));
        assert_eq!(two[0].detail.as_deref(), Some("아니 그래도"), "{two:?}");
        assert_eq!(stuck(&"나는 집에 갔다. ".repeat(4))[0].detail.as_deref(), Some("나는 집에 갔다."));
        assert_eq!(stuck(&"하나둘셋넷".repeat(12))[0].rule, "stuck", "띄어쓰기 없는 반복");

        let o = run(&format!("그가 말했다. {}끝", "그래서 ".repeat(10)), "나", &only_stuck(LintMode::Fix));
        assert_eq!(o.content, "그가 말했다. 그래서 그래서 끝");
        assert!(o.findings[0].fixed);
        let o = run(&"하나둘셋넷".repeat(12), "나", &only_stuck(LintMode::Fix));
        assert_eq!(o.content, "하나둘셋넷하나둘셋넷");
        // 표시만(레거시)이면 동작하지 않음
        let t = "그래서 ".repeat(10);
        assert_eq!(run(&t, "나", &only_stuck(LintMode::Report)).content, t);
    }

    #[test]
    fn a_response_cut_at_the_limit_is_judged_a_little_stricter() {
        let t = "그래서 ".repeat(6);
        assert!(run_with(&t, "나", &only_stuck(LintMode::Fix), false).findings.is_empty());
        assert_eq!(run_with(&t, "나", &only_stuck(LintMode::Fix), true).findings.len(), 1);
    }

    #[test]
    fn banned_words_use_boundaries_for_latin_and_substrings_for_hangul() {
        let s = |words: &[&str], mode| LintSetting {
            unclosed: LintMode::Off,
            repeat: LintMode::Off,
            stuck: LintMode::Off,
            impersonate: LintMode::Off,

            banned: mode,
            banned_words: words.iter().map(|w| w.to_string()).collect(),
            ..Default::default()
        };
        assert!(run("He said hello", "나", &s(&["ai"], LintMode::Fix)).findings.is_empty(), "said에 걸리지 않음");
        assert_eq!(run("The AI replied. ai!", "나", &s(&["ai"], LintMode::Fix)).findings[0].text, "금지어: ai ×2");
        let o = run(
            "알량한 그의 알량한을 본 사슴",
            "나",
            &s(&["알량한", "헤드라이트 사슴", "알량한"], LintMode::Fix),
        );
        assert_eq!(o.findings[0].detail.as_deref(), Some("알량한"), "걸린 단어만, 중복 없이 나열: {:?}", o.findings);
        let o = run("알량한 척하는 사슴", "나", &s(&["알량한", "사슴"], LintMode::Fix));
        assert_eq!(o.content, " 척하는 ");
        assert_eq!(o.findings[0].detail.as_deref(), Some("알량한\u{1f}사슴"));
    }
}

#[cfg(test)]
mod normalize_tests {
    use super::*;

    fn only_norm(f: impl Fn(&mut LintSetting)) -> LintSetting {
        let mut s = LintSetting {
            unclosed: LintMode::Off,
            repeat: LintMode::Off,
            stuck: LintMode::Off,
            impersonate: LintMode::Off,
            banned: LintMode::Off,

            ..Default::default()
        };
        f(&mut s);
        s
    }

    #[test]
    fn straight_quotes_converts_variants_and_preserves_protected_zones() {
        let s = only_norm(|s| s.straight_quotes = true);
        let input = "‶안녕″ ‘세상’ “테스트”\n`‶코드″` <div class=\"a\" data-q=\"“x”\">본문</div>\n```\n‶펜스″\n```";
        let o = run(input, "나", &s);
        assert_eq!(
            o.content,
            "\"안녕\" '세상' \"테스트\"\n`‶코드″` <div class=\"a\" data-q=\"“x”\">본문</div>\n```\n‶펜스″\n```"
        );
        assert_eq!(o.findings.len(), 1);
        assert_eq!(o.findings[0].rule, "straightQuotes");
    }

    #[test]
    fn straight_quotes_runs_before_unclosed_so_unclosed_quote_closes_cleanly() {
        let s = only_norm(|s| {
            s.straight_quotes = true;
            s.unclosed = LintMode::Fix;
        });
        let o = run("‶안녕", "나", &s);
        assert_eq!(o.content, "\"안녕\"");
    }

    #[test]
    fn ellipsis_normalizes_dots_and_repeated_ellipsis_outside_urls_and_code() {
        let s = only_norm(|s| s.normalize_ellipsis = true);
        let input = "글쎄... 정말...... …… .. `a...b` https://example.com/a...b";
        let o = run(input, "나", &s);
        assert_eq!(o.content, "글쎄… 정말… … .. `a...b` https://example.com/a...b");
    }

    #[test]
    fn markdown_normalization_unifies_syntax_without_breaking_identifiers_or_hashtags() {
        let s = only_norm(|s| s.normalize_markdown = true);
        let input = "##제목\n#해시태그\n* 항목1\n  + 항목2\n***\n__굵게__ _기울임_ snake_case_var `foo_bar`";
        let o = run(input, "나", &s);
        assert_eq!(
            o.content,
            "## 제목\n#해시태그\n- 항목1\n  - 항목2\n---\n**굵게** *기울임* snake_case_var `foo_bar`"
        );
    }

    #[test]
    fn emphasis_spaces_trims_inner_padding_but_keeps_lists_and_math() {
        let s = only_norm(|s| s.trim_emphasis_spaces = true);
        let input = "* 안녕 * 그리고 ** 굵게 **\n* 목록 항목\n2 * 3 * 4";
        let o = run(input, "나", &s);
        assert_eq!(o.content, "*안녕* 그리고 **굵게**\n* 목록 항목\n2 * 3 * 4");
    }

    #[test]
    fn whitespace_trims_trailing_spaces_and_collapses_blank_lines_outside_fences() {
        let s = only_norm(|s| s.normalize_whitespace = true);
        let input = "첫 줄   \n\n\n\n둘째 줄\t\n```\n코드   \n\n\n끝\n```";
        let o = run(input, "나", &s);
        assert_eq!(o.content, "첫 줄\n\n둘째 줄\n```\n코드   \n\n\n끝\n```");
    }
}
