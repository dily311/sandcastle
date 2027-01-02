use crate::{
    regex_engine::{compile_pattern, pattern_source},
    LoreEntry, TavernError, MAX_INPUT_BYTES, MAX_PATTERN_BYTES,
};
use regex_automata::{
    meta::Regex,
    util::{prefilter::Prefilter, syntax},
    MatchKind, PatternID, PatternSet, Span,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

// Limit work, not the number of World Info keys. Check the deadline between
// bounded builds and scans; a single engine call can finish after the deadline.
const WORK_TIME: Duration = Duration::from_millis(500);
const BATCH_BYTES: usize = 8 * 1024;
const CACHE_SLOTS: usize = 32;

// Lower values take precedence when several keys are unresolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoreIssue {
    Invalid,
    Limit,
    Budget,
}

type Hit = Result<bool, LoreIssue>;

enum Program {
    // Pattern IDs are dense in the standard set. None routes just that key
    // to a separately cached program, without reparsing the batch on a hit.
    Set(Regex, Option<Prefilter>, Vec<Option<PatternID>>),
    Extended(fancy_regex::Regex),
    Split,
    Problem(LoreIssue),
}

impl Program {
    fn build(keys: &[&str]) -> Self {
        let source = |key: &str| {
            let (body, flags) = pattern(key).ok_or(TavernError::Regex)?;
            pattern_source(body, &flags.replacen('u', "", 1)).map(|(s, _)| s)
        };
        let mut hirs = Vec::with_capacity(keys.len());
        let mut ids = Vec::with_capacity(keys.len());
        for key in keys {
            let hir = source(key).ok().and_then(|s| syntax::parse(&s).ok());
            ids.push(hir.map(|hir| {
                let id = PatternID::must(hirs.len());
                hirs.push(hir);
                id
            }));
        }
        if keys.len() > 1 || !hirs.is_empty() {
            let config = Regex::config()
                .match_kind(MatchKind::All)
                .nfa_size_limit(Some(1024 * 1024))
                .hybrid_cache_capacity(256 * 1024)
                .dfa_size_limit(Some(256 * 1024));
            if let Ok(set) = Regex::builder()
                .configure(config)
                .build_many_from_hir(&hirs)
            {
                // A missing mandatory prefix can rule out the whole batch. Every
                // candidate is still checked against the complete original text.
                let prefixes = Prefilter::from_hirs_prefix(MatchKind::LeftmostFirst, &hirs);
                return Self::Set(set, prefixes, ids);
            }
        }
        // Only a set that exceeds the engine's build limits needs splitting.
        if keys.len() > 1 {
            return Self::Split;
        }
        match source(keys[0]).and_then(|s| compile_pattern(&s)) {
            Ok(re) => Self::Extended(re),
            Err(TavernError::Limit) => Self::Problem(LoreIssue::Limit),
            Err(_) => Self::Problem(LoreIssue::Invalid),
        }
    }
}

fn pattern(key: &str) -> Option<(&str, &str)> {
    key.strip_prefix('/')?.rsplit_once('/')
}

struct Cached {
    keys: Vec<String>,
    program: Arc<Program>,
}

/// Owned by the open store. Only compiled programs are shared across prompts.
/// Evicting a batch just makes its next use a cold compile.
#[derive(Default)]
pub struct LoreCache(Mutex<VecDeque<Cached>>);

impl LoreCache {
    fn lookup(cache: &mut VecDeque<Cached>, keys: &[&str]) -> Option<Arc<Program>> {
        let i = cache.iter().position(|p| p.keys == keys)?;
        let entry = cache.remove(i)?;
        let program = entry.program.clone();
        cache.push_front(entry);
        Some(program)
    }

    fn get(&self, keys: &[&str]) -> Arc<Program> {
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(program) = Self::lookup(&mut cache, keys) {
            return program;
        }
        drop(cache);
        let program = Arc::new(Program::build(keys));
        if matches!(*program, Program::Split) {
            return program;
        }
        let mut cache = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // Another prompt can finish compiling the same batch while unlocked.
        if let Some(existing) = Self::lookup(&mut cache, keys) {
            return existing;
        }
        cache.push_front(Cached {
            keys: keys.iter().map(|k| k.to_string()).collect(),
            program: program.clone(),
        });
        cache.truncate(CACHE_SLOTS);
        program
    }
}

/// Only the messages visible to this request. Matches never cross a message boundary.
pub struct LoreMatcher {
    messages: Vec<String>,
    folded: Vec<String>,
    results: HashMap<String, Hit>,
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

    fn scan(&mut self, cache: &LoreCache, keys: &[&str], deadline: Instant) {
        if keys.is_empty() || Instant::now() >= deadline {
            return;
        }
        let program = cache.get(keys);
        let (ids, count) = match &*program {
            Program::Problem(issue) => {
                self.results.insert(keys[0].to_owned(), Err(*issue));
                return;
            }
            Program::Split => {
                let (a, b) = keys.split_at(keys.len() / 2);
                self.scan(cache, a, deadline);
                self.scan(cache, b, deadline);
                return;
            }
            Program::Set(set, _, ids) => (ids.as_slice(), set.pattern_len()),
            Program::Extended(_) => ([Some(PatternID::ZERO)].as_slice(), 1),
        };
        let mut hits = PatternSet::new(count);
        let mut incomplete = None;
        for text in &self.messages {
            if hits.is_full() {
                break;
            }
            if Instant::now() >= deadline {
                incomplete.get_or_insert(LoreIssue::Budget);
                break;
            }
            if text.len() > MAX_INPUT_BYTES {
                incomplete = Some(LoreIssue::Limit);
                continue;
            }
            match &*program {
                Program::Set(set, prefixes, _) => {
                    if prefixes.as_ref().is_some_and(|p| {
                        p.find(text.as_bytes(), Span::from(0..text.len())).is_none()
                    }) {
                        continue;
                    }
                    set.which_overlapping_matches(&regex_automata::Input::new(text), &mut hits);
                }
                Program::Extended(re) => match re.is_match(text) {
                    Ok(true) => {
                        hits.insert(PatternID::ZERO);
                        break;
                    }
                    Ok(false) => {}
                    Err(_) => incomplete = Some(LoreIssue::Limit),
                },
                Program::Problem(_) | Program::Split => unreachable!(),
            }
        }
        for (key, id) in keys.iter().zip(ids) {
            let Some(id) = id else {
                self.scan(cache, &[*key], deadline);
                continue;
            };
            let result = if hits.contains(*id) {
                Ok(true)
            } else {
                incomplete.map_or(Ok(false), Err)
            };
            self.results.insert(key.to_string(), result);
        }
    }

    fn prepare<'a>(
        &mut self,
        cache: &LoreCache,
        keys: impl Iterator<Item = &'a String>,
        deadline: Instant,
    ) {
        let mut seen = HashSet::new();
        let mut batch = Vec::new();
        let mut bytes = 0;
        for key in keys {
            let Some((body, _)) = pattern(key) else {
                continue;
            };
            if self.results.contains_key(key) || !seen.insert(key) {
                continue;
            }
            if body.is_empty() || key.len() > MAX_PATTERN_BYTES {
                self.results.insert(
                    key.clone(),
                    Err(if body.is_empty() {
                        LoreIssue::Invalid
                    } else {
                        LoreIssue::Limit
                    }),
                );
                continue;
            }
            if bytes + key.len() > BATCH_BYTES {
                self.scan(cache, &batch, deadline);
                if Instant::now() >= deadline {
                    return;
                }
                bytes = 0;
                batch.clear();
            }
            batch.push(key.as_str());
            bytes += key.len();
        }
        self.scan(cache, &batch, deadline);
    }

    // Unknown results never count as a miss in a negative condition.
    fn condition(&self, keys: &[String], logic: u32) -> Hit {
        let all = matches!(logic, 2 | 3);
        let positive = !matches!(logic, 1 | 2);
        let mut problem = None;
        for key in keys {
            let hit = if pattern(key).is_some() {
                self.results
                    .get(key)
                    .copied()
                    .unwrap_or(Err(LoreIssue::Budget))
            } else {
                let word = key.to_lowercase();
                Ok(!word.is_empty() && self.folded.iter().any(|s| s.contains(&word)))
            };
            match hit {
                Ok(value) if (value == positive) != all => return Ok(!all),
                Ok(_) => {}
                Err(reason) => problem = Some(reason.min(problem.unwrap_or(LoreIssue::Budget))),
            }
        }
        problem.map_or(Ok(all), Err)
    }

    /// Return decisions in insertion order. Do not spend time compiling
    /// secondary conditions for entries whose primary keys did not match.
    pub fn evaluate(&mut self, cache: &LoreCache, entries: &[&LoreEntry]) -> Vec<Hit> {
        self.evaluate_until(cache, entries, Instant::now() + WORK_TIME)
    }

    fn evaluate_until(
        &mut self,
        cache: &LoreCache,
        entries: &[&LoreEntry],
        deadline: Instant,
    ) -> Vec<Hit> {
        self.prepare(
            cache,
            entries
                .iter()
                .filter(|e| e.enabled && !e.constant)
                .flat_map(|e| &e.keys),
            deadline,
        );
        let mut hits: Vec<_> = entries
            .iter()
            .map(|e| {
                if !e.enabled || e.constant {
                    Ok(e.enabled)
                } else {
                    self.condition(&e.keys, 0)
                }
            })
            .collect();
        let selective = |e: &&LoreEntry, hit: &Hit| {
            *hit == Ok(true) && !e.constant && e.selective && !e.secondary_keys.is_empty()
        };
        self.prepare(
            cache,
            entries
                .iter()
                .zip(&hits)
                .filter(|(e, h)| selective(e, h))
                .flat_map(|(e, _)| &e.secondary_keys),
            deadline,
        );
        for (e, hit) in entries.iter().zip(&mut hits) {
            if selective(e, hit) {
                *hit = self.condition(&e.secondary_keys, e.selective_logic);
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_world_info_keys_survive_the_script_limit() {
        let mut matcher = LoreMatcher::new(vec!["port-5000".into()]);
        let entry = LoreEntry {
            enabled: true,
            keys: (1..=5000).map(|n| format!("/^port-{n}$/")).collect(),
            ..Default::default()
        };
        assert_eq!(
            matcher.evaluate_until(
                &LoreCache::default(),
                &[&entry],
                Instant::now() + Duration::from_secs(30)
            ),
            [Ok(true)]
        );
    }

    impl LoreMatcher {
        fn matches(&mut self, key: &str) -> Option<bool> {
            let entry = LoreEntry {
                enabled: true,
                keys: vec![key.into()],
                ..Default::default()
            };
            self.evaluate(&LoreCache::default(), &[&entry])[0].ok()
        }
        fn triggered(&mut self, entry: &LoreEntry) -> bool {
            self.evaluate(&LoreCache::default(), &[entry])[0] == Ok(true)
        }
    }

    #[test]
    fn invalid_keys_are_reported_even_before_the_first_message() {
        let mut matcher = LoreMatcher::new(vec![]);
        let entry = LoreEntry {
            enabled: true,
            keys: vec!["/(/".into()],
            ..Default::default()
        };
        assert_eq!(
            matcher.evaluate(&LoreCache::default(), &[&entry]),
            [Err(LoreIssue::Invalid)]
        );
    }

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

    #[test]
    fn unknowns_do_not_enable_exclusions_or_block_literal_fallbacks() {
        let entries: Vec<_> = [0, 1, 2, 3]
            .map(|logic| LoreEntry {
                keys: vec!["/other/".into(), "port".into()],
                enabled: true,
                selective: true,
                secondary_keys: vec!["/fog/".into()],
                selective_logic: logic,
                ..Default::default()
            })
            .into();
        let mut matcher = LoreMatcher::new(vec!["Port".into()]);
        let cache = LoreCache::default();
        let refs = entries.iter().collect::<Vec<_>>();
        assert_eq!(
            matcher.evaluate_until(&cache, &refs, Instant::now()),
            [Err(LoreIssue::Budget); 4]
        );
        assert_eq!(
            matcher.evaluate(&cache, &refs),
            [Ok(false), Ok(true), Ok(true), Ok(false)]
        );
    }

    #[test]
    fn mixed_batches_reuse_programs_and_preserve_neighbours() {
        let cache = LoreCache::default();
        let mut keys = Vec::new();
        for batch in 0..4 {
            for i in 0..66 {
                keys.push(match i {
                    20 => format!("/port(?=-{batch})/"),
                    40 => format!("/({batch}/"),
                    _ => format!("/^{batch}-{i:02}{}$/", "x".repeat(118)),
                });
            }
        }
        let run = || {
            let mut messages = vec!["port-2".to_string()];
            for i in [19, 21, 39, 41] {
                messages.push(format!("2-{i}{}", "x".repeat(118)));
            }
            let mut matcher = LoreMatcher::new(messages);
            matcher.prepare(
                &cache,
                keys.iter(),
                Instant::now() + Duration::from_secs(30),
            );
            for (i, key) in keys.iter().enumerate() {
                let expected = match i % 66 {
                    40 => Err(LoreIssue::Invalid),
                    19 | 20 | 21 | 39 | 41 => Ok(i / 66 == 2),
                    _ => Ok(false),
                };
                assert_eq!(matcher.results[key], expected, "{key}");
            }
            cache
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|e| e.program.clone())
                .collect::<Vec<_>>()
        };
        let cold = run();
        assert!(cold.len() <= 4 + 8);
        let warm = run();
        assert_eq!(cold.len(), warm.len());
        assert!(cold.iter().zip(warm).all(|(a, b)| Arc::ptr_eq(a, &b)));
    }

    #[test]
    fn concurrent_misses_share_one_cache_entry() {
        let cache = LoreCache::default();
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let workers = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        cache.get(&[r"/\w{10}/"])
                    })
                })
                .collect::<Vec<_>>();
            for worker in workers {
                let program = worker.join().unwrap();
                assert!(Arc::ptr_eq(&program, &cache.get(&[r"/\w{10}/"])));
            }
        });
        assert_eq!(cache.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn source_and_compiler_limits_are_not_syntax_errors() {
        let mut keys: Vec<_> = (2042..=2048)
            .map(|n| format!("/{}/ims", "a".repeat(n)))
            .collect();
        keys.push("/a{1000000}/".into());
        let mut matcher = LoreMatcher::new(vec![]);
        matcher.prepare(
            &LoreCache::default(),
            keys.iter(),
            Instant::now() + Duration::from_secs(30),
        );
        assert_eq!(matcher.results[&keys[0]], Ok(false));
        for key in &keys[1..] {
            assert_eq!(
                matcher.results[key],
                Err(LoreIssue::Limit),
                "length {}",
                key.len()
            );
        }
    }

    #[test]
    fn condition_prefers_invalid_then_limit_to_budget_in_either_order() {
        let mut matcher = LoreMatcher::new(vec![]);
        matcher
            .results
            .insert("/(/".into(), Err(LoreIssue::Invalid));
        matcher
            .results
            .insert("/large/".into(), Err(LoreIssue::Limit));
        let mut keys = vec!["/large/".into(), "/pending/".into()];
        for issue in [LoreIssue::Limit, LoreIssue::Invalid] {
            assert_eq!(matcher.condition(&keys, 0), Err(issue));
            keys.reverse();
            assert_eq!(matcher.condition(&keys, 0), Err(issue));
            keys.push("/(/".into());
        }
    }

    #[test]
    fn shared_programs_never_share_message_results() {
        let cache = LoreCache::default();
        let entry = LoreEntry {
            enabled: true,
            keys: vec!["/harbo[u]?r/i".into(); 5],
            ..Default::default()
        };
        for (text, want) in [("Harbour", true), ("away", false)] {
            let mut matcher = LoreMatcher::new(vec![text.into()]);
            assert_eq!(matcher.evaluate(&cache, &[&entry]), [Ok(want)]);
            assert_eq!(matcher.results.len(), 1);
        }
        assert_eq!(cache.0.lock().unwrap().len(), 1);
    }

    #[test]
    #[ignore = "run with --release --ignored --nocapture for local World Info timing"]
    fn lore_scale() {
        for n in [100, 500, 1000, 5000] {
            let entries: Vec<_> = (1..=n)
                .map(|i| LoreEntry {
                    enabled: true,
                    keys: vec![format!(r"/port-{i}\b/i")],
                    ..Default::default()
                })
                .collect();
            let refs = entries.iter().collect::<Vec<_>>();
            let cache = LoreCache::default();
            let mut messages = vec!["광장에는 아직 아무도 없었다. ".repeat(8); 40];
            messages.push(format!("PORT-{n}"));
            let mut times = vec![];
            for _ in 0..6 {
                let mut matcher = LoreMatcher::new(messages.clone());
                let start = Instant::now();
                let hits = matcher.evaluate(&cache, &refs);
                times.push(start.elapsed());
                assert_eq!(hits.iter().filter(|x| x.is_err()).count(), 0);
                assert_eq!(hits.last(), Some(&Ok(true)));
                assert_eq!(hits.iter().filter(|x| **x == Ok(true)).count(), 1);
            }
            times[1..].sort();
            println!("n={n} cold={:?} warm_median={:?}", times[0], times[3]);
        }
    }
}
