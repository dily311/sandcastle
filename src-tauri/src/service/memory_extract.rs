use std::sync::{Arc, Mutex};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use story::{Event, MemoryOp, RunBy, Store, TaskState};

use crate::{
    adapter::{AiProvider, ProviderCall},
    models::ai_service::{ApiProfiles, ChatOptions, PromptMessage, PromptMessageItem, PromptRole},
    service::prompts::PromptRegistry,
    task::{Request, TaskManager},
};

pub const DEFAULT_EXTRACT_MAX_TOKENS: u32 = 1600;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedEpisode {
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub quotes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedWorldFact {
    pub kind: String,
    pub fact_key: String,
    pub title: String,
    #[serde(default = "default_ongoing")]
    pub status: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub volatile: bool,
    pub origin_seq: Option<i64>,
}

fn default_ongoing() -> String {
    "ongoing".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedBelief {
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default = "default_witnessed")]
    pub source_kind: String,
    #[serde(default)]
    pub is_private: bool,
    pub origin_seq: Option<i64>,
}

fn default_witnessed() -> String {
    "witnessed".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedCharacterMemory {
    pub owner_id: String,
    pub topic_key: String,
    pub op: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub emotion: String,
    #[serde(default)]
    pub tension: String,
    #[serde(default)]
    pub is_private: bool,
    pub origin_seq: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedExtraction {
    pub world_episode: Option<ExtractedEpisode>,
    pub world_facts: Vec<ExtractedWorldFact>,
    pub character_beliefs: Vec<ExtractedBelief>,
    pub character_memories: Vec<ExtractedCharacterMemory>,
    pub failed_sections: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionReport {
    pub saved_episode: bool,
    pub saved_facts: u32,
    pub saved_beliefs: u32,
    pub saved_memories: u32,
    pub failed_sections: Vec<String>,
    pub aborted_stale: bool,
}

/// Guardrail #8: strips `<think>` blocks and HTML status widgets before memory extraction.
pub fn sanitize_for_extraction(text: &str) -> String {
    let think_re = Regex::new(r"(?is)<think>.*?</think>").unwrap();
    let style_re = Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap();
    let status_re = Regex::new(r"(?is)<(?:div|details|table|section)\b[^>]*>.*?</(?:div|details|table|section)>").unwrap();
    let tag_re = Regex::new(r"<[^>]+>").unwrap();
    let s = think_re.replace_all(text, "");
    let s = style_re.replace_all(&s, "");
    let s = status_re.replace_all(&s, "");
    let s = tag_re.replace_all(&s, "");
    s.trim().to_owned()
}

pub fn compute_source_hash(events: &[Event]) -> String {
    // Deterministic 128-bit FNV-1a over (story, seq, rev, body) with zero external crypto deps.
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    for ev in events {
        mix(&mut h1, ev.story.as_bytes());
        mix(&mut h1, &ev.seq.to_le_bytes());
        mix(&mut h1, &ev.rev.to_le_bytes());
        mix(&mut h1, ev.body.as_bytes());
        mix(&mut h1, b"\x1e");

        mix(&mut h2, ev.body.as_bytes());
        mix(&mut h2, &ev.rev.to_le_bytes());
        mix(&mut h2, &ev.seq.to_le_bytes());
        mix(&mut h2, ev.story.as_bytes());
        mix(&mut h2, b"\x1f");
    }
    format!("{h1:016x}{h2:016x}")
}

fn strip_code_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.find('\n').map_or(rest, |idx| &rest[idx + 1..]);
        after_lang.strip_suffix("```").unwrap_or(after_lang).trim()
    } else {
        trimmed
    }
}

/// Independently validates each section so a single malformed character entry never discards
/// valid world episode, world facts, or other characters' memories.
pub fn parse_extraction_sections(raw: &str) -> ParsedExtraction {
    let mut out = ParsedExtraction::default();
    let cleaned = strip_code_fence(raw);
    let root: Value = match serde_json::from_str::<Value>(cleaned) {
        Ok(v) if v.is_object() => v,
        _ => {
            out.failed_sections.push("root_json".into());
            return out;
        }
    };

    if let Some(ep_val) = root.get("world_episode") {
        if !ep_val.is_null() {
            match serde_json::from_value::<ExtractedEpisode>(ep_val.clone()) {
                Ok(ep) if !ep.title.trim().is_empty() && !ep.summary.trim().is_empty() => {
                    out.world_episode = Some(ep);
                }
                _ => out.failed_sections.push("world_episode".into()),
            }
        }
    }

    if let Some(arr) = root.get("world_facts").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            match serde_json::from_value::<ExtractedWorldFact>(item.clone()) {
                Ok(f)
                    if matches!(f.kind.as_str(), "event" | "place" | "item" | "promise")
                        && matches!(f.status.as_str(), "ongoing" | "done" | "cancelled")
                        && !f.fact_key.trim().is_empty()
                        && !f.title.trim().is_empty() =>
                {
                    out.world_facts.push(f);
                }
                _ => out.failed_sections.push(format!("world_facts[{idx}]")),
            }
        }
    }

    if let Some(arr) = root.get("character_beliefs").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            match serde_json::from_value::<ExtractedBelief>(item.clone()) {
                Ok(b)
                    if matches!(b.source_kind.as_str(), "witnessed" | "heard" | "inferred")
                        && !b.owner_id.trim().is_empty()
                        && !b.topic_key.trim().is_empty()
                        && !b.value.trim().is_empty() =>
                {
                    out.character_beliefs.push(b);
                }
                _ => out.failed_sections.push(format!("character_beliefs[{idx}]")),
            }
        }
    }

    if let Some(arr) = root.get("character_memories").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            match serde_json::from_value::<ExtractedCharacterMemory>(item.clone()) {
                Ok(m)
                    if matches!(m.op.as_str(), "create" | "update" | "resolve" | "noop") && !m.owner_id.trim().is_empty() && !m.topic_key.trim().is_empty() =>
                {
                    out.character_memories.push(m);
                }
                _ => out.failed_sections.push(format!("character_memories[{idx}]")),
            }
        }
    }

    out
}

pub struct ExtractParams<'a> {
    pub request_id: &'a str,
    pub story_id: &'a str,
    pub start_seq: i64,
    pub end_seq: i64,
    pub witnesses: &'a [String],
    pub run_by: RunBy,
    pub max_output_tokens: u32,
}

/// Runs a single unified AI call for an episode range across all participating witnesses,
/// validates each section independently, checks source hash staleness before commit,
/// and never auto-retries.
#[allow(clippy::too_many_arguments)]
pub async fn extract_episode_unified<P: AiProvider + ?Sized + 'static>(
    db: Arc<Mutex<Store>>,
    tasks: &TaskManager,
    provider: &'static P,
    http: &reqwest::Client,
    profile: &ApiProfiles,
    credential: &str,
    params: ExtractParams<'_>,
) -> story::Result<ExtractionReport> {
    let (prompt, source_hash, story_date) = {
        let store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
        let witness_refs: Vec<&str> = params.witnesses.iter().map(String::as_str).collect();
        let events: Vec<Event> = store
            .view(params.story_id, &witness_refs)?
            .into_iter()
            .filter(|e| e.kind == "message" && e.seq >= params.start_seq && e.seq <= params.end_seq)
            .collect();
        if events.is_empty() {
            return Ok(ExtractionReport {
                saved_episode: false,
                saved_facts: 0,
                saved_beliefs: 0,
                saved_memories: 0,
                failed_sections: Vec::new(),
                aborted_stale: false,
            });
        }
        let source_hash = compute_source_hash(&events);
        let story_date = events.last().and_then(|e| e.at.get(..10)).unwrap_or("2026-01-01").to_owned();

        let people = store.people_for_story(params.witnesses)?;
        let names: std::collections::HashMap<String, String> = people.into_iter().map(|p| (p.id, p.name)).collect();

        let mut transcript = String::new();
        for ev in &events {
            let speaker = ev
                .actor_name
                .as_deref()
                .or_else(|| ev.actor.as_deref().and_then(|id| names.get(id).map(String::as_str)))
                .unwrap_or("Unknown");
            let clean = sanitize_for_extraction(&ev.body);
            if !clean.is_empty() {
                transcript.push_str(&format!("[seq:{}] {}: {}\n", ev.seq, speaker, clean));
            }
        }

        // Supply existing ongoing world facts & up to 10 existing memories per witness so the model can pick update/resolve/noop.
        let mut context_lines = String::new();
        let existing_facts = store.list_world_facts(params.story_id, Some(&witness_refs))?;
        if !existing_facts.is_empty() {
            context_lines.push_str("Existing world_facts:\n");
            for f in existing_facts.iter().take(12) {
                context_lines.push_str(&format!("- ({}) {} [{}]: {}\n", f.kind, f.fact_key, f.status, f.detail));
            }
        }
        for w in params.witnesses {
            let mems = store.list_character_memories(params.story_id, w, false)?;
            if !mems.is_empty() {
                let label = names.get(w).map(String::as_str).unwrap_or(w);
                context_lines.push_str(&format!("Existing memories for {label} (owner_id={w}):\n"));
                for m in mems.iter().take(10) {
                    context_lines.push_str(&format!("- {}: {} (emotion: {}, tension: {})\n", m.topic_key, m.summary, m.emotion, m.tension));
                }
            }
        }

        let participants = params
            .witnesses
            .iter()
            .map(|id| format!("{} (owner_id={id})", names.get(id).map(String::as_str).unwrap_or(id)))
            .collect::<Vec<_>>()
            .join(", ");

        let registry = PromptRegistry::from_store(&store)?;
        let system = registry.get("memory.episode_extract").unwrap_or_default().to_owned();
        let user_body = format!("Participants: {participants}\nDate: {story_date}\n\n{context_lines}\nTranscript:\n{transcript}");
        let prompt = PromptMessage {
            messages: vec![
                PromptMessageItem {
                    role: PromptRole::System,
                    content: system,
                    images: vec![],
                    token: 0,
                },
                PromptMessageItem {
                    role: PromptRole::User,
                    content: user_body,
                    images: vec![],
                    token: 0,
                },
            ],
            chat_options: ChatOptions {
                max_tokens: Some(params.max_output_tokens.max(256)),
                ..ChatOptions::default()
            },
        };
        (prompt, source_hash, story_date)
    };

    // E4: enforce max 1 extraction call per `(story_id, end_seq)` unless reattaching an existing request_id.
    if tasks.get(params.request_id)?.is_none() {
        tasks.check_and_record_turn_call(params.story_id, params.end_seq, "memory_extract")?;
    }
    let call = ProviderCall { http, profile, credential };
    let handle = tasks.start(
        Request {
            id: params.request_id,
            story: params.story_id,
            kind: "memory_extract",
            run_by: params.run_by,
        },
        provider,
        &call,
        &prompt,
        |_| {},
    )?;

    let task = handle.wait().await.map_err(|_| story::Error::MissingEvent)?;
    if task.state != TaskState::Completed {
        return Ok(ExtractionReport {
            saved_episode: false,
            saved_facts: 0,
            saved_beliefs: 0,
            saved_memories: 0,
            failed_sections: vec!["provider_call".into()],
            aborted_stale: false,
        });
    }

    let parsed = parse_extraction_sections(&task.draft);
    let mut store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
    let witness_refs: Vec<&str> = params.witnesses.iter().map(String::as_str).collect();

    // Stale guard: verify source events have not been edited/deleted while extraction ran.
    let current_events: Vec<Event> = store
        .view(params.story_id, &witness_refs)?
        .into_iter()
        .filter(|e| e.kind == "message" && e.seq >= params.start_seq && e.seq <= params.end_seq)
        .collect();
    if compute_source_hash(&current_events) != source_hash {
        return Ok(ExtractionReport {
            saved_episode: false,
            saved_facts: 0,
            saved_beliefs: 0,
            saved_memories: 0,
            failed_sections: parsed.failed_sections,
            aborted_stale: true,
        });
    }

    let mut report = ExtractionReport {
        saved_episode: false,
        saved_facts: 0,
        saved_beliefs: 0,
        saved_memories: 0,
        failed_sections: parsed.failed_sections,
        aborted_stale: false,
    };

    if let Some(ep) = parsed.world_episode {
        store.record_episode(
            params.story_id,
            params.start_seq,
            params.end_seq,
            &story_date,
            &ep.title,
            &ep.summary,
            &ep.quotes,
            &witness_refs,
            &source_hash,
            false,
        )?;
        let _ = store.expire_turns_through(params.story_id, params.end_seq);
        report.saved_episode = true;
    }

    for f in parsed.world_facts {
        let origin = f.origin_seq.or(Some(params.end_seq));
        if store
            .upsert_world_fact(
                params.story_id,
                &f.kind,
                &f.fact_key,
                &f.title,
                &f.status,
                &f.detail,
                origin,
                &story_date,
                f.volatile,
                &witness_refs,
                false,
            )?
            .is_some()
        {
            report.saved_facts += 1;
        }
    }

    for b in parsed.character_beliefs {
        // Only allow beliefs for witnesses actually present in this episode.
        if !params.witnesses.iter().any(|w| w == &b.owner_id) {
            report.failed_sections.push(format!("character_belief.unknown_owner:{}", b.owner_id));
            continue;
        }
        if store
            .upsert_character_belief(
                params.story_id,
                &b.owner_id,
                &b.topic_key,
                &b.value,
                &b.detail,
                &b.source_kind,
                None,
                b.origin_seq.or(Some(params.end_seq)),
                b.is_private,
                false,
            )?
            .is_some()
        {
            report.saved_beliefs += 1;
        }
    }

    for m in parsed.character_memories {
        if !params.witnesses.iter().any(|w| w == &m.owner_id) {
            report.failed_sections.push(format!("character_memory.unknown_owner:{}", m.owner_id));
            continue;
        }
        let op = match m.op.as_str() {
            "create" => MemoryOp::Create,
            "update" => MemoryOp::Update,
            "resolve" => MemoryOp::Resolve,
            _ => MemoryOp::Noop,
        };
        if store
            .apply_character_memory_op(
                params.story_id,
                &m.owner_id,
                &m.topic_key,
                op,
                &m.summary,
                &m.emotion,
                &m.tension,
                m.origin_seq.or(Some(params.end_seq)),
                &story_date,
                m.is_private,
                false,
            )?
            .is_some()
        {
            report.saved_memories += 1;
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::json;
    use story::{ClockDriver, NewEvent, Store};
    use tokio::sync::Notify;

    use super::*;
    use crate::{
        adapter::{
            testutil::{ScriptedProvider, ScriptedReply},
            Generation, OnDelta,
        },
        error::AppError,
    };

    fn test_profile() -> ApiProfiles {
        ApiProfiles {
            id: "p1".into(),
            name: "Cheap".into(),
            provider: "openai".into(),
            format_type: "openai".into(),
            base_url: "http://127.0.0.1".into(),
            model: "fake-model".into(),
            custom_models: vec![],
            verified: true,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn sanitize_strips_think_and_html_status_blocks() {
        let dirty = "<think>secret reasoning</think><div class=\"status-box\">HP 100</div>Hello Yuna!";
        assert_eq!(sanitize_for_extraction(dirty), "Hello Yuna!");
    }

    #[tokio::test]
    async fn unified_extract_5_characters_uses_exact_1_call_and_saves_partial_valid_sections() {
        let mut store = Store::in_memory().unwrap();
        store.add_person("me", "persona", "Me").unwrap();
        for i in 1..=5 {
            store.add_person(&format!("c{i}"), "character", &format!("Char{i}")).unwrap();
        }
        store.create_story("s", "Group", ClockDriver::Manual, "2026-12-14T10:00:00Z").unwrap();
        let all_refs = ["me", "c1", "c2", "c3", "c4", "c5"];
        let seq1 = store
            .append(
                "s",
                NewEvent::new(
                    "2026-12-14T10:00:00Z",
                    "scene",
                    "message",
                    "<think>hmm</think><div class=\"hud\">MP 50</div>Let us plan the Busan trip.",
                    &all_refs,
                )
                .actor("me"),
            )
            .unwrap();
        let seq2 = store
            .append(
                "s",
                NewEvent::new("2026-12-14T10:00:00Z", "scene", "message", "Count me in!", &all_refs).actor("c1"),
            )
            .unwrap();

        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();

        // Valid episode + fact + 4 valid characters + 1 malformed character entry (missing value) -> partial save!
        let payload = json!({
            "world_episode": {
                "title": "Busan Trip Planning",
                "summary": "Me and Char1..Char5 agreed to plan a Busan trip.",
                "quotes": ["\"Count me in!\" [event seq: 2]"]
            },
            "world_facts": [
                { "kind": "event", "fact_key": "busan_trip", "title": "Busan Trip", "status": "ongoing", "detail": "Planning stage", "volatile": false, "origin_seq": seq1 }
            ],
            "character_beliefs": [
                { "owner_id": "c1", "topic_key": "busan_trip", "value": "going", "detail": "excited", "source_kind": "witnessed", "is_private": false },
                { "owner_id": "c2", "topic_key": "busan_trip", "value": "", "detail": "broken empty value", "source_kind": "witnessed", "is_private": false }
            ],
            "character_memories": [
                { "owner_id": "c1", "topic_key": "trip_mood", "op": "create", "summary": "Char1 felt excited.", "emotion": "happy", "tension": "", "is_private": false },
                { "owner_id": "c3", "topic_key": "trip_mood", "op": "create", "summary": "Char3 was quietly nervous.", "emotion": "nervous", "tension": "unsure about budget", "is_private": true },
                { "owner_id": "c4", "topic_key": "trip_mood", "op": "create", "summary": "Char4 agreed.", "emotion": "calm", "tension": "", "is_private": false },
                { "owner_id": "c5", "topic_key": "trip_mood", "op": "invalid_op", "summary": "broken", "emotion": "", "tension": "", "is_private": false }
            ]
        })
        .to_string();

        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::text(payload)])));
        let http = reqwest::Client::new();
        let profile = test_profile();
        let witnesses: Vec<String> = all_refs.iter().map(|s| (*s).to_owned()).collect();

        let report = extract_episode_unified(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            ExtractParams {
                request_id: "ext-1",
                story_id: "s",
                start_seq: seq1,
                end_seq: seq2,
                witnesses: &witnesses,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_EXTRACT_MAX_TOKENS,
            },
        )
        .await
        .unwrap();

        assert_eq!(provider.call_count(), 1, "5 characters extracted in exactly 1 AI call");
        assert!(!report.aborted_stale);
        assert!(report.saved_episode);
        assert_eq!(report.saved_facts, 1);
        assert_eq!(report.saved_beliefs, 1);
        assert_eq!(report.saved_memories, 3);
        assert_eq!(report.failed_sections, vec!["character_beliefs[1]", "character_memories[3]"]);

        // Verify sanitized prompt stripped <think> and <div class="hud">.
        let sent_prompt = &provider.calls()[0].prompt.messages[1].content;
        assert!(!sent_prompt.contains("secret reasoning") && !sent_prompt.contains("MP 50"));
        assert!(sent_prompt.contains("Let us plan the Busan trip."));
    }

    struct SlowProvider {
        started: Arc<Notify>,
        release: Arc<Notify>,
        reply: String,
    }

    #[async_trait]
    impl AiProvider for SlowProvider {
        async fn generate(&self, _call: &ProviderCall<'_>, _prompt: &PromptMessage, _on_delta: &mut OnDelta<'_>) -> Result<Generation, AppError> {
            self.started.notify_one();
            self.release.notified().await;
            Ok(Generation {
                content: self.reply.clone(),
                usage: Some((10, 10)),
                cached_tokens: None,
                cache_write_tokens: None,
                input_excludes_cache: false,
                finish_reason: Some("stop".into()),
            })
        }

        async fn list_models(&self, _call: &ProviderCall<'_>) -> Result<Vec<String>, AppError> {
            unreachable!()
        }
    }

    #[tokio::test]
    async fn stale_guard_aborts_commit_if_source_event_edited_mid_extraction() {
        let mut store = Store::in_memory().unwrap();
        store.add_person("me", "persona", "Me").unwrap();
        store.add_person("yuna", "character", "Yuna").unwrap();
        store.create_story("s", "S", ClockDriver::Manual, "2026-12-14T10:00:00Z").unwrap();
        let seq1 = store
            .append(
                "s",
                NewEvent::new("2026-12-14T10:00:00Z", "scene", "message", "original line", &["me", "yuna"]).actor("me"),
            )
            .unwrap();
        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();

        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let provider: &'static SlowProvider = Box::leak(Box::new(SlowProvider {
            started: started.clone(),
            release: release.clone(),
            reply: json!({
                "world_episode": { "title": "Stale", "summary": "Should not save", "quotes": [] }
            })
            .to_string(),
        }));
        let http = reqwest::Client::new();
        let profile = test_profile();
        let witnesses = vec!["me".to_owned(), "yuna".to_owned()];

        let db_edit = db.clone();
        let started_wait = started.clone();
        let release_go = release.clone();
        let editor = tokio::spawn(async move {
            started_wait.notified().await;
            db_edit.lock().unwrap().edit("s", seq1, "edited line mid-flight").unwrap();
            release_go.notify_one();
        });

        let report = extract_episode_unified(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            ExtractParams {
                request_id: "ext-stale",
                story_id: "s",
                start_seq: seq1,
                end_seq: seq1,
                witnesses: &witnesses,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_EXTRACT_MAX_TOKENS,
            },
        )
        .await
        .unwrap();
        editor.await.unwrap();

        assert!(report.aborted_stale);
        assert!(!report.saved_episode);
        assert!(db.lock().unwrap().list_episodes("s", None).unwrap().is_empty());
    }
}
