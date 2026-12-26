use crate::{
    regex_engine::compile_pattern, LoreEntry, MAX_INPUT_BYTES, MAX_PATTERN_BYTES, MAX_RULES,
};
use std::collections::HashMap;

/// One prompt's visible messages. Keep the originals for case-sensitive
/// patterns and the folded text for ordinary keywords and speaker selection.
pub struct LoreMatcher {
    messages: Vec<String>,
    folded: Vec<String>,
    results: HashMap<String, Option<bool>>,
}

impl LoreMatcher {
    pub fn new(messages: Vec<String>) -> Self {
        let folded = messages.iter().map(|s| s.to_lowercase()).collect();
        Self {
            messages,
            folded,
            results: HashMap::new(),
        }
    }

    pub fn folded(&self) -> &[String] {
        &self.folded
    }

    fn matches(&mut self, key: &str) -> Option<bool> {
        let Some((pattern, flags)) = key.strip_prefix('/').and_then(|rest| rest.rsplit_once('/'))
        else {
            let word = key.to_lowercase();
            return Some(!word.is_empty() && self.folded.iter().any(|s| s.contains(&word)));
        };
        if let Some(result) = self.results.get(key) {
            return *result;
        }
        if pattern.is_empty() || key.len() > MAX_PATTERN_BYTES || self.results.len() >= MAX_RULES {
            return None;
        }
        // Unicode is already on. Global matching has no effect on a boolean test.
        let flags = flags.replacen('u', "", 1);
        let result = compile_pattern(pattern, &flags).and_then(|(re, _)| {
            let mut miss = Some(false);
            for text in &self.messages {
                if text.len() > MAX_INPUT_BYTES {
                    miss = None;
                    continue;
                }
                if re.is_match(text).ok()? {
                    return Some(true);
                }
            }
            miss
        });
        self.results.insert(key.to_owned(), result);
        result
    }

    pub fn triggered(&mut self, entry: &LoreEntry) -> bool {
        if !entry.keys.iter().any(|k| self.matches(k) == Some(true)) {
            return false;
        }
        if !entry.selective || entry.secondary_keys.is_empty() {
            return true;
        }
        // Unknown results cannot satisfy a negative condition.
        let mut hits = entry.secondary_keys.iter().map(|k| self.matches(k));
        match entry.selective_logic {
            1 => hits.any(|hit| hit == Some(false)),
            2 => hits.all(|hit| hit == Some(false)),
            3 => hits.all(|hit| hit == Some(true)),
            _ => hits.any(|hit| hit == Some(true)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lore_patterns_respect_case_boundaries_and_literal_keywords() {
        let mut matcher = LoreMatcher::new(vec!["A+B 항구/등대".into(), "Fog\nPIER 12".into()]);
        for key in [
            "a+b",
            r"/항구\/등대/u",
            r"/^pier \d{1,3}$/gim",
            "/Fog.*PIER/s",
            "/등대(?=$)/",
        ] {
            assert_eq!(matcher.matches(key), Some(true), "{key}");
        }
        for key in ["A.B", " A+B ", "/pier/", "/등대.*Fog/s", "/^PIER/"] {
            assert_eq!(matcher.matches(key), Some(false), "{key}");
        }
        for key in [
            "//",
            "/(/",
            "/x/ii",
            "/x/z",
            "/x/uu",
            &format!("/{}/", "x".repeat(MAX_PATTERN_BYTES)),
        ] {
            assert_eq!(matcher.matches(key), None, "{key}");
        }
    }

    #[test]
    fn secondary_lore_patterns_and_round_trip() {
        let book = crate::parse_lorebook(
            br#"{"entries":{"0":{
            "key":["/(/","/ship[0-9]{1,3}/i"],"selective":true,"keysecondary":["/^FOG/","sun"]
        }}}"#,
        )
        .unwrap();
        let json = crate::export_lorebook_json(&book).unwrap();
        let mut entry = crate::parse_lorebook(json.as_bytes())
            .unwrap()
            .entries
            .remove(0);
        let mut matcher = LoreMatcher::new(vec!["SHIP27".into(), "FOG".into()]);
        for (logic, expected) in [(0, true), (1, true), (2, false), (3, false)] {
            entry.selective_logic = logic;
            assert_eq!(matcher.triggered(&entry), expected);
        }
        entry.secondary_keys = vec!["/(/".into()];
        entry.selective_logic = 2;
        assert!(!matcher.triggered(&entry));
    }
}
