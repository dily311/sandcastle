//! Offline token counts from the Gemma 4 vocabulary, scaled to the model that will read the text.
//!
//! The counts equal Gemini's own `countTokens`. Other vocabularies differ mostly in how they
//! split non-ASCII text, so only those pieces are scaled.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    hash::{BuildHasher, RandomState},
    io::Read,
    sync::{LazyLock, Mutex},
};

/// Built by `scripts/build-gemma-pieces.py`.
static PACKED: &[u8] = include_bytes!("../assets/gemma4-pieces.bin");
const SPACE: &str = "\u{2581}";
const NONE: usize = usize::MAX;
const CACHED_TEXTS: usize = 1 << 16;

struct Pieces {
    /// Merge priority of every multi-character piece. Lower merges first.
    merged: HashMap<&'static [u8], u32>,
    singles: HashMap<&'static [u8], ()>,
}

static PIECES: LazyLock<Pieces> = LazyLock::new(|| {
    let mut raw = Vec::new();
    // The asset is compiled in and covered by tests. Without it every count would fall back to
    // bytes, which only makes prompts shorter.
    let _ = flate2::read::DeflateDecoder::new(PACKED).read_to_end(&mut raw);
    let raw: &'static [u8] = raw.leak();
    let (count, mut rest) = raw
        .split_first_chunk()
        .map_or((0, raw), |(n, rest)| (u32::from_le_bytes(*n), rest));
    let mut next = || {
        let (len, tail) = rest.split_first()?;
        let (piece, tail) = tail.split_at_checked(usize::from(*len))?;
        rest = tail;
        Some(piece)
    };
    Pieces {
        merged: (0..count).map_while(|rank| Some((next()?, rank))).collect(),
        singles: std::iter::from_fn(&mut next)
            .map(|piece| (piece, ()))
            .collect(),
    }
});

#[derive(Clone, Copy, Default)]
struct Split {
    ascii: u32,
    wide: u32,
}

/// Byte-pair merging in priority order, leftmost first.
fn split(text: &str) -> Split {
    let text = text.replace(' ', SPACE);
    let bytes = text.as_bytes();
    let mut start: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let n = start.len();
    start.push(bytes.len());
    let mut end: Vec<usize> = (1..=n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| i.checked_sub(1).unwrap_or(NONE)).collect();
    let pieces = &*PIECES;
    let rank = |a: usize, b: usize, end: &[usize]| {
        // `b` is alive and directly follows `a`.
        pieces.merged.get(&bytes[start[a]..start[end[b]]]).copied()
    };
    let mut queue = BinaryHeap::new();
    for i in 1..n {
        if let Some(r) = rank(i - 1, i, &end) {
            queue.push(Reverse((r, i - 1, end[i])));
        }
    }
    let mut alive = vec![true; n];
    while let Some(Reverse((_, a, to))) = queue.pop() {
        let b = end.get(a).copied().unwrap_or(n);
        // Skip pairs that changed since they were queued.
        if !alive[a] || b >= n || end[b] != to {
            continue;
        }
        end[a] = to;
        alive[b] = false;
        if to < n {
            prev[to] = a;
            if let Some(r) = rank(a, to, &end) {
                queue.push(Reverse((r, a, end[to])));
            }
        }
        if prev[a] != NONE {
            if let Some(r) = rank(prev[a], a, &end) {
                queue.push(Reverse((r, prev[a], to)));
            }
        }
    }
    let mut out = Split::default();
    for i in (0..n).filter(|&i| alive[i]) {
        let piece = &bytes[start[i]..start[end[i]]];
        let known = end[i] - i > 1 || pieces.singles.contains_key(piece);
        let tokens = if known { 1 } else { piece.len() as u32 };
        if piece.is_ascii()
            || piece
                .strip_prefix(SPACE.as_bytes())
                .is_some_and(<[u8]>::is_ascii)
        {
            out.ascii = out.ascii.saturating_add(tokens);
        } else {
            out.wide = out.wide.saturating_add(tokens);
        }
    }
    out
}

/// History messages are counted again on every turn.
fn cached(text: &str) -> Split {
    static HASHER: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    static SEEN: LazyLock<Mutex<HashMap<(u64, usize), Split>>> = LazyLock::new(Mutex::default);
    let key = (HASHER.hash_one(text), text.len());
    let lock = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = lock().get(&key) {
        return *found;
    }
    let counted = split(text);
    let mut seen = lock();
    if seen.len() >= CACHED_TEXTS {
        seen.clear();
    }
    seen.insert(key, counted);
    counted
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenCounter {
    ascii_percent: u32,
    wide_percent: u32,
}

impl TokenCounter {
    /// The factors are API counts of Korean prose divided by Gemma's (December 2026), rounded up:
    /// GPT 1.07, Qwen 0.98, DeepSeek 1.22, GLM 1.39, Claude 1.71.
    pub fn new(provider_kind: &str, model: &str) -> Self {
        let model = model.to_ascii_lowercase();
        let has = |names: &[&str]| names.iter().any(|name| model.contains(name));
        let wide_percent =
            if matches!(provider_kind, "gemini" | "vertex" | "fake") || has(&["gemini", "gemma"]) {
                100
            } else if provider_kind == "claude" || has(&["claude"]) {
                190
            } else if has(&["gpt", "qwen"]) {
                115
            } else if has(&["deepseek"]) {
                135
            } else {
                // GLM, and a cautious guess for vocabularies that were not measured.
                155
            };
        // Claude also splits English finer: 1.11 times Gemma's count, and 1.75 from 4.7 on.
        let ascii_percent = match wide_percent {
            190 if crate::claude_version(&model).is_none_or(|version| version >= (4, 7)) => 180,
            190 => 115,
            _ => 100,
        };
        Self {
            ascii_percent,
            wide_percent,
        }
    }

    pub fn count(self, text: &str) -> u32 {
        let split = cached(text);
        let scaled = |n: u32, percent: u32| (u64::from(n) * u64::from(percent)).div_ceil(100);
        (scaled(split.ascii, self.ascii_percent) + scaled(split.wide, self.wide_percent))
            .try_into()
            .unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KO: &str = "항구의 등대는 오늘도 안개 속에서 깜빡였다. \"정말 돌아온 거야?\" 유나가 떨리는 목소리로 물었다.\n\n그녀는 빨간 목도리를 꼭 쥔 채 한 걸음 다가섰다.";

    #[test]
    fn counts_match_gemini_count_tokens() {
        // `gemini-3-flash-preview:countTokens` minus its one start token.
        let gemini = TokenCounter::new("gemini", "gemini-3-flash-preview");
        for (text, expected) in [
            ("", 0),
            (KO, 52),
            ("The lighthouse at Port Aurelia flickered through the fog. \"Did you really come back?\" Yuna asked, her voice trembling.\n\n*She stepped closer.*", 33),
            ("{\"events\":[{\"seq\":12,\"body\":\"약속을 지켰다\"}],\"audience_ids\":[\"me\",\"yuna\"]}", 27),
            ("灯台の光が霧の中で瞬いていた。「本当に帰ってきたの？」", 15),
            ("ㅋㅋㅋㅋ 🥺💕 ~♡ ……뷁", 8),
        ] {
            assert_eq!(gemini.count(text), expected, "{text}");
        }
    }

    #[test]
    fn only_wide_text_is_scaled_per_model() {
        let count = |kind, model, text| TokenCounter::new(kind, model).count(text);
        let base = count("gemini", "gemini-3-flash-preview", KO);
        assert!(count("claude", "claude-haiku-4-5", KO) > base * 17 / 10);
        assert!(count("openai", "anthropic/claude-haiku-4.5", KO) > base * 17 / 10);
        assert!(count("novelai", "glm-4-6", KO) > base * 14 / 10);
        assert!((KO.len() as u32) > count("claude", "claude-haiku-4-5", KO));
        let english = "She stepped closer.";
        assert_eq!(
            count("openai", "gpt-5", english),
            count("gemini", "", english)
        );
    }

    #[test]
    fn new_claude_counts_english_higher() {
        // `anthropic/claude-haiku-5.5` and `claude-haiku-4.5` through OpenRouter, December 2026.
        let english = "Yuna climbed the spiral stairs of the lighthouse and wiped the small window that faced the sea. The forecast promised thick fog tonight, so she had already replaced the wick of the lamp. ".repeat(12);
        let count = |model| TokenCounter::new("claude", model).count(&english);
        println!(
            "{} {}",
            count("claude-haiku-4-5"),
            count("claude-haiku-5-5")
        );
        assert!((492..560).contains(&count("claude-haiku-4-5")));
        assert!((779..880).contains(&count("claude-haiku-5-5")));
        assert_eq!(count("claude-sonnet-5-6"), count("claude-opus-4-7"));
    }

    #[test]
    fn long_text_without_spaces_stays_fast() {
        let text = "灯台の光が霧の中で瞬いていた。".repeat(20_000);
        let started = std::time::Instant::now();
        assert!(split(&text).wide > 100_000);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}
