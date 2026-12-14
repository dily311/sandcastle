use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use story::{NewArcBlock, RunBy, Store, TaskState};

use crate::{
    adapter::{AiProvider, ProviderCall},
    models::ai_service::{ApiProfiles, ChatOptions, PromptMessage, PromptMessageItem, PromptRole},
    service::prompts::PromptRegistry,
    task::{Request, TaskManager},
};

pub const DEFAULT_COMPRESS_MAX_TOKENS: u32 = 900;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompressedBlock {
    #[serde(default)]
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub quotes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CompressionReport {
    pub arc_id: Option<String>,
    pub tier: u8,
    pub saved_blocks: u32,
    pub failed_scopes: Vec<String>,
    pub aborted_stale: bool,
}

pub struct CompressParams<'a> {
    pub request_id_prefix: &'a str,
    pub story_id: &'a str,
    pub start_seq: i64,
    pub end_seq: i64,
    pub run_by: RunBy,
    pub max_output_tokens: u32,
    /// When `true` (default for automatic background runs), enforces Tier 2 (>=5 episodes or >=7 days)
    /// and Tier 3 (>=4 Tier 2 arcs) eligibility thresholds before making any AI call.
    pub enforce_thresholds: bool,
}

/// Audits non-quoted summary text for ambiguous third-person pronouns (Guardrail #5).
/// Quoted dialogue inside `"..."` or `「...」` is ignored so verbatim character quotes remain untouched.
pub fn audit_tier_pronouns(summary: &str) -> Vec<String> {
    let mut unquoted = String::with_capacity(summary.len());
    let mut in_ascii_quote = false;
    let mut in_corner_quote = false;
    for ch in summary.chars() {
        match ch {
            '"' => {
                in_ascii_quote = !in_ascii_quote;
                unquoted.push(' ');
            }
            '「' => {
                in_corner_quote = true;
                unquoted.push(' ');
            }
            '」' => {
                in_corner_quote = false;
                unquoted.push(' ');
            }
            _ if !in_ascii_quote && !in_corner_quote => unquoted.push(ch),
            _ => {}
        }
    }
    let mut hits = Vec::new();
    for raw in unquoted.split(|c: char| !c.is_alphanumeric() && c != '\'') {
        let lower = raw.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "he" | "she" | "they" | "him" | "her" | "them" | "his" | "hers" | "their" | "theirs"
        ) || matches!(raw, "그녀" | "그녀는" | "그녀가" | "그녀를" | "그가" | "그는" | "그들은" | "그들이")
        {
            hits.push(raw.to_owned());
        }
    }
    hits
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

pub fn parse_compressed_block(raw: &str) -> Option<CompressedBlock> {
    let cleaned = strip_code_fence(raw);
    let parsed: CompressedBlock = serde_json::from_str(cleaned).ok()?;
    if parsed.summary.trim().is_empty() {
        return None;
    }
    Some(parsed)
}

fn compute_scope_hash(items: &[(String, String)]) -> String {
    // Deterministic 128-bit FNV-1a over (source_id, source_fingerprint).
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    for (id, fp) in items {
        mix(&mut h1, id.as_bytes());
        mix(&mut h1, b"\x1d");
        mix(&mut h1, fp.as_bytes());
        mix(&mut h1, b"\x1e");

        mix(&mut h2, fp.as_bytes());
        mix(&mut h2, b"\x1d");
        mix(&mut h2, id.as_bytes());
        mix(&mut h2, b"\x1f");
    }
    format!("{h1:016x}{h2:016x}")
}

struct ScopeJob {
    witness_key: String,
    witnesses: Vec<String>,
    source_ids: Vec<String>,
    event_seqs: Vec<i64>,
    source_hash: String,
    prompt: PromptMessage,
}

struct ValidatedBlock {
    witness_key: String,
    witnesses: Vec<String>,
    source_ids: Vec<String>,
    event_seqs: Vec<i64>,
    source_hash: String,
    block: CompressedBlock,
}

/// Compresses active Tier 1 episodes in `start_seq..=end_seq` into ONE Tier 2 Arc container
/// with strictly witness-isolated `arc_blocks` (S7-A).
///
/// Each distinct `witness_key` is compressed in its own isolated AI call containing ONLY that
/// scope's episodes — physically preventing one character's secrets from ever entering another
/// scope's compression prompt. Partial failures save valid scopes with 0 auto-retries.
#[allow(clippy::too_many_arguments)]
pub async fn compress_episodes_to_arc<P: AiProvider + ?Sized + 'static>(
    db: Arc<Mutex<Store>>,
    tasks: &TaskManager,
    provider: &'static P,
    http: &reqwest::Client,
    profile: &ApiProfiles,
    credential: &str,
    params: CompressParams<'_>,
) -> story::Result<CompressionReport> {
    let (jobs, min_seq, max_seq, start_date, end_date) = {
        let store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
        let mut groups = store.episodes_grouped_by_witness(params.story_id, params.start_seq, params.end_seq)?;
        if params.enforce_thresholds {
            groups.retain(|_, eps| Store::tier2_scope_eligible(eps));
        }
        if groups.is_empty() {
            return Ok(CompressionReport {
                arc_id: None,
                tier: 2,
                saved_blocks: 0,
                failed_scopes: Vec::new(),
                aborted_stale: false,
            });
        }
        let registry = PromptRegistry::from_store(&store)?;
        let system = registry.get("memory.arc_compress").unwrap_or_default().to_owned();

        let all_witness_ids: Vec<String> = groups
            .values()
            .flat_map(|eps| eps.iter().flat_map(|e| e.witnesses.iter().cloned()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let names: HashMap<String, String> = store.people_for_story(&all_witness_ids)?.into_iter().map(|p| (p.id, p.name)).collect();

        let mut min_seq = i64::MAX;
        let mut max_seq = i64::MIN;
        let mut start_date = String::new();
        let mut end_date = String::new();
        let mut jobs = Vec::with_capacity(groups.len());

        for (witness_key, eps) in groups {
            let mut body = String::new();
            let mut source_ids = Vec::with_capacity(eps.len());
            let mut hash_items = Vec::with_capacity(eps.len());
            let mut event_seqs = BTreeSet::new();
            let witnesses = eps[0].witnesses.clone();
            let scope_names = witnesses
                .iter()
                .map(|id| names.get(id).map(String::as_str).unwrap_or(id.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
            body.push_str(&format!("Visibility scope witnesses: {scope_names}\n\nEpisodes:\n"));

            for ep in &eps {
                min_seq = min_seq.min(ep.start_seq);
                max_seq = max_seq.max(ep.end_seq);
                if start_date.is_empty() || ep.story_date < start_date {
                    start_date = ep.story_date.clone();
                }
                if end_date.is_empty() || ep.story_date > end_date {
                    end_date = ep.story_date.clone();
                }
                source_ids.push(ep.id.clone());
                hash_items.push((ep.id.clone(), format!("{}|{}", ep.source_hash, ep.summary)));
                for s in ep.start_seq..=ep.end_seq {
                    event_seqs.insert(s);
                }
                body.push_str(&format!("- [{}] {}: {}\n", ep.story_date, ep.title, ep.summary));
                for q in &ep.quotes {
                    body.push_str(&format!("  Quote: {q}\n"));
                }
            }

            let source_hash = compute_scope_hash(&hash_items);
            let prompt = PromptMessage {
                messages: vec![
                    PromptMessageItem {
                        role: PromptRole::System,
                        content: system.clone(),
                        images: vec![],
                        token: 0,
                    },
                    PromptMessageItem {
                        role: PromptRole::User,
                        content: body,
                        images: vec![],
                        token: 0,
                    },
                ],
                chat_options: ChatOptions {
                    max_tokens: Some(params.max_output_tokens.max(256)),
                    ..ChatOptions::default()
                },
            };
            jobs.push(ScopeJob {
                witness_key,
                witnesses,
                source_ids,
                event_seqs: event_seqs.into_iter().collect(),
                source_hash,
                prompt,
            });
        }

        (jobs, min_seq, max_seq, start_date, end_date)
    };

    let call = ProviderCall { http, profile, credential };
    let mut validated: Vec<ValidatedBlock> = Vec::new();
    let mut failed_scopes: Vec<String> = Vec::new();

    for job in jobs {
        let req_id = format!("{}:t2:{}", params.request_id_prefix, job.witness_key);
        let handle = tasks.start(
            Request {
                id: &req_id,
                story: params.story_id,
                kind: "memory_compress_t2",
                run_by: params.run_by,
            },
            provider,
            &call,
            &job.prompt,
            |_| {},
        )?;
        let task = handle.wait().await.map_err(|_| story::Error::MissingEvent)?;
        if task.state != TaskState::Completed {
            failed_scopes.push(job.witness_key);
            continue;
        }
        match parse_compressed_block(&task.draft) {
            Some(block) => validated.push(ValidatedBlock {
                witness_key: job.witness_key,
                witnesses: job.witnesses,
                source_ids: job.source_ids,
                event_seqs: job.event_seqs,
                source_hash: job.source_hash,
                block,
            }),
            None => failed_scopes.push(job.witness_key),
        }
    }

    if validated.is_empty() {
        return Ok(CompressionReport {
            arc_id: None,
            tier: 2,
            saved_blocks: 0,
            failed_scopes,
            aborted_stale: false,
        });
    }

    // Stale guard: verify every candidate scope's active Tier 1 episodes are still unchanged.
    let mut store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
    let current_groups = store.episodes_grouped_by_witness(params.story_id, params.start_seq, params.end_seq)?;
    let mut fresh: Vec<ValidatedBlock> = Vec::new();
    let mut aborted_stale = false;
    for cand in validated {
        let current_hash = current_groups.get(&cand.witness_key).map(|eps| {
            let items: Vec<(String, String)> = eps.iter().map(|ep| (ep.id.clone(), format!("{}|{}", ep.source_hash, ep.summary))).collect();
            compute_scope_hash(&items)
        });
        if current_hash.as_deref() == Some(cand.source_hash.as_str()) {
            fresh.push(cand);
        } else {
            aborted_stale = true;
        }
    }

    if fresh.is_empty() {
        return Ok(CompressionReport {
            arc_id: None,
            tier: 2,
            saved_blocks: 0,
            failed_scopes,
            aborted_stale,
        });
    }

    let arc_title = fresh
        .iter()
        .find_map(|b| {
            let t = b.block.title.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        })
        .unwrap_or_else(|| format!("Arc {start_date}~{end_date}"));

    let witness_ref_vecs: Vec<Vec<&str>> = fresh.iter().map(|b| b.witnesses.iter().map(String::as_str).collect()).collect();
    let edge_vecs: Vec<Vec<(&str, &str)>> = fresh.iter().map(|b| b.source_ids.iter().map(|id| ("episode", id.as_str())).collect()).collect();
    let new_blocks: Vec<NewArcBlock<'_>> = fresh
        .iter()
        .enumerate()
        .map(|(idx, b)| NewArcBlock {
            witnesses: &witness_ref_vecs[idx],
            summary: b.block.summary.trim(),
            quotes: &b.block.quotes,
            source_hash: &b.source_hash,
            source_edges: &edge_vecs[idx],
            event_seqs: &b.event_seqs,
        })
        .collect();

    let saved = store.record_arc(params.story_id, 2, min_seq, max_seq, &start_date, &end_date, &arc_title, &new_blocks, false)?;

    Ok(CompressionReport {
        arc_id: Some(saved.id),
        tier: 2,
        saved_blocks: saved.blocks.len() as u32,
        failed_scopes,
        aborted_stale,
    })
}

/// Compresses active Tier 2 Arc blocks in `start_seq..=end_seq` into ONE Tier 3 Chronicle
/// container with strictly witness-isolated `arc_blocks` (S7-A + S7-B).
#[allow(clippy::too_many_arguments)]
pub async fn compress_arcs_to_chronicle<P: AiProvider + ?Sized + 'static>(
    db: Arc<Mutex<Store>>,
    tasks: &TaskManager,
    provider: &'static P,
    http: &reqwest::Client,
    profile: &ApiProfiles,
    credential: &str,
    params: CompressParams<'_>,
) -> story::Result<CompressionReport> {
    let (jobs, min_seq, max_seq, start_date, end_date) = {
        let store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
        let mut groups = store.tier2_blocks_grouped_by_witness(params.story_id, params.start_seq, params.end_seq)?;
        if params.enforce_thresholds {
            groups.retain(|_, blks| Store::tier3_scope_eligible(blks));
        }
        if groups.is_empty() {
            return Ok(CompressionReport {
                arc_id: None,
                tier: 3,
                saved_blocks: 0,
                failed_scopes: Vec::new(),
                aborted_stale: false,
            });
        }
        let registry = PromptRegistry::from_store(&store)?;
        let system = registry.get("memory.chronicle_compress").unwrap_or_default().to_owned();

        let all_witness_ids: Vec<String> = groups
            .values()
            .flat_map(|blks| blks.iter().flat_map(|b| b.witnesses.iter().cloned()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let names: HashMap<String, String> = store.people_for_story(&all_witness_ids)?.into_iter().map(|p| (p.id, p.name)).collect();

        let mut min_seq = i64::MAX;
        let mut max_seq = i64::MIN;
        let mut start_date = String::new();
        let mut end_date = String::new();
        let mut jobs = Vec::with_capacity(groups.len());

        for (witness_key, blks) in groups {
            let mut body = String::new();
            let mut source_ids = Vec::with_capacity(blks.len());
            let mut hash_items = Vec::with_capacity(blks.len());
            let witnesses = blks[0].witnesses.clone();
            let scope_names = witnesses
                .iter()
                .map(|id| names.get(id).map(String::as_str).unwrap_or(id.as_str()))
                .collect::<Vec<_>>()
                .join(", ");
            body.push_str(&format!("Visibility scope witnesses: {scope_names}\n\nArcs:\n"));

            for blk in &blks {
                min_seq = min_seq.min(blk.start_seq);
                max_seq = max_seq.max(blk.end_seq);
                if start_date.is_empty() || blk.start_date < start_date {
                    start_date = blk.start_date.clone();
                }
                if end_date.is_empty() || blk.end_date > end_date {
                    end_date = blk.end_date.clone();
                }
                source_ids.push(blk.id.clone());
                hash_items.push((blk.id.clone(), format!("{}|{}", blk.source_hash, blk.summary)));
                body.push_str(&format!("- [{}~{}] {}: {}\n", blk.start_date, blk.end_date, blk.arc_title, blk.summary));
                for q in &blk.quotes {
                    body.push_str(&format!("  Quote: {q}\n"));
                }
            }

            let source_hash = compute_scope_hash(&hash_items);
            let prompt = PromptMessage {
                messages: vec![
                    PromptMessageItem {
                        role: PromptRole::System,
                        content: system.clone(),
                        images: vec![],
                        token: 0,
                    },
                    PromptMessageItem {
                        role: PromptRole::User,
                        content: body,
                        images: vec![],
                        token: 0,
                    },
                ],
                chat_options: ChatOptions {
                    max_tokens: Some(params.max_output_tokens.max(256)),
                    ..ChatOptions::default()
                },
            };
            jobs.push(ScopeJob {
                witness_key,
                witnesses,
                source_ids,
                event_seqs: Vec::new(),
                source_hash,
                prompt,
            });
        }

        (jobs, min_seq, max_seq, start_date, end_date)
    };

    let call = ProviderCall { http, profile, credential };
    let mut validated: Vec<ValidatedBlock> = Vec::new();
    let mut failed_scopes: Vec<String> = Vec::new();

    for job in jobs {
        let req_id = format!("{}:t3:{}", params.request_id_prefix, job.witness_key);
        let handle = tasks.start(
            Request {
                id: &req_id,
                story: params.story_id,
                kind: "memory_compress_t3",
                run_by: params.run_by,
            },
            provider,
            &call,
            &job.prompt,
            |_| {},
        )?;
        let task = handle.wait().await.map_err(|_| story::Error::MissingEvent)?;
        if task.state != TaskState::Completed {
            failed_scopes.push(job.witness_key);
            continue;
        }
        match parse_compressed_block(&task.draft) {
            Some(block) => validated.push(ValidatedBlock {
                witness_key: job.witness_key,
                witnesses: job.witnesses,
                source_ids: job.source_ids,
                event_seqs: job.event_seqs,
                source_hash: job.source_hash,
                block,
            }),
            None => failed_scopes.push(job.witness_key),
        }
    }

    if validated.is_empty() {
        return Ok(CompressionReport {
            arc_id: None,
            tier: 3,
            saved_blocks: 0,
            failed_scopes,
            aborted_stale: false,
        });
    }

    let mut store = db.lock().map_err(|_| story::Error::LockPoisoned)?;
    let current_groups = store.tier2_blocks_grouped_by_witness(params.story_id, params.start_seq, params.end_seq)?;
    let mut fresh: Vec<ValidatedBlock> = Vec::new();
    let mut aborted_stale = false;
    for cand in validated {
        let current_hash = current_groups.get(&cand.witness_key).map(|blks| {
            let items: Vec<(String, String)> = blks
                .iter()
                .map(|blk| (blk.id.clone(), format!("{}|{}", blk.source_hash, blk.summary)))
                .collect();
            compute_scope_hash(&items)
        });
        if current_hash.as_deref() == Some(cand.source_hash.as_str()) {
            fresh.push(cand);
        } else {
            aborted_stale = true;
        }
    }

    if fresh.is_empty() {
        return Ok(CompressionReport {
            arc_id: None,
            tier: 3,
            saved_blocks: 0,
            failed_scopes,
            aborted_stale,
        });
    }

    let chronicle_title = fresh
        .iter()
        .find_map(|b| {
            let t = b.block.title.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        })
        .unwrap_or_else(|| format!("Chronicle {start_date}~{end_date}"));

    let witness_ref_vecs: Vec<Vec<&str>> = fresh.iter().map(|b| b.witnesses.iter().map(String::as_str).collect()).collect();
    let edge_vecs: Vec<Vec<(&str, &str)>> = fresh
        .iter()
        .map(|b| b.source_ids.iter().map(|id| ("arc_block", id.as_str())).collect())
        .collect();
    let new_blocks: Vec<NewArcBlock<'_>> = fresh
        .iter()
        .enumerate()
        .map(|(idx, b)| NewArcBlock {
            witnesses: &witness_ref_vecs[idx],
            summary: b.block.summary.trim(),
            quotes: &b.block.quotes,
            source_hash: &b.source_hash,
            source_edges: &edge_vecs[idx],
            event_seqs: &b.event_seqs,
        })
        .collect();

    let saved = store.record_arc(
        params.story_id,
        3,
        min_seq,
        max_seq,
        &start_date,
        &end_date,
        &chronicle_title,
        &new_blocks,
        false,
    )?;

    Ok(CompressionReport {
        arc_id: Some(saved.id),
        tier: 3,
        saved_blocks: saved.blocks.len() as u32,
        failed_scopes,
        aborted_stale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use serde_json::json;
    use story::{ClockDriver, NewEvent};
    use tokio::sync::Notify;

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

    #[tokio::test]
    async fn s7a_physical_prompt_isolation_partial_failure_and_zero_retries() {
        let mut store = Store::in_memory().unwrap();
        store.add_person("a", "persona", "User").unwrap();
        store.add_person("yuna", "character", "Yuna").unwrap();
        store.add_person("minji", "character", "Minji").unwrap();
        store.create_story("s", "Trip", ClockDriver::Manual, "2026-12-01T10:00:00Z").unwrap();

        let s1 = store
            .append(
                "s",
                NewEvent::new("2026-12-01T10:00:00Z", "scene", "message", "Secret Busan plan", &["a", "yuna"]).actor("a"),
            )
            .unwrap();
        let s2 = store
            .append(
                "s",
                NewEvent::new("2026-12-02T10:00:00Z", "scene", "message", "Quiet cafe visit", &["a", "minji"]).actor("a"),
            )
            .unwrap();
        let s3 = store
            .append(
                "s",
                NewEvent::new("2026-12-03T10:00:00Z", "scene", "message", "Group dinner", &["a", "yuna", "minji"]).actor("a"),
            )
            .unwrap();

        store
            .record_episode(
                "s",
                s1,
                s1,
                "2026-12-01",
                "Busan Secret",
                "User and Yuna planned a secret Busan trip.",
                &[],
                &["a", "yuna"],
                "h1",
                false,
            )
            .unwrap();
        store
            .record_episode(
                "s",
                s2,
                s2,
                "2026-12-02",
                "Cafe Visit",
                "User and Minji visited a cozy cafe.",
                &[],
                &["a", "minji"],
                "h2",
                false,
            )
            .unwrap();
        store
            .record_episode(
                "s",
                s3,
                s3,
                "2026-12-03",
                "Group Dinner",
                "Everyone had dinner together.",
                &[],
                &["a", "yuna", "minji"],
                "h3",
                false,
            )
            .unwrap();

        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();

        // BTreeMap iterates witness_keys in sorted order: "a,minji", "a,minji,yuna", "a,yuna".
        // Make the middle scope ("a,minji,yuna") return malformed JSON to verify partial save + 0 auto-retries.
        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([
            ScriptedReply::text(json!({ "title": "December Arc", "summary": "User and Minji bonded at a cafe.", "quotes": [] }).to_string()),
            ScriptedReply::text("not-valid-json"),
            ScriptedReply::text(json!({ "title": "December Arc", "summary": "User and Yuna planned a secret Busan trip.", "quotes": [] }).to_string()),
        ])));
        let http = reqwest::Client::new();
        let profile = test_profile();

        let report = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "cmp-s7a",
                story_id: "s",
                start_seq: s1,
                end_seq: s3,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: false,
            },
        )
        .await
        .unwrap();

        // Exactly 3 calls (1 per witness scope, 0 auto-retries on failure!).
        assert_eq!(provider.call_count(), 3);
        assert_eq!(report.tier, 2);
        assert_eq!(report.saved_blocks, 2);
        assert_eq!(report.failed_scopes, vec!["a,minji,yuna"]);
        assert!(!report.aborted_stale);

        // Verify proper nouns only (0 ambiguous third-person pronouns) in saved Tier 2 summaries.
        {
            let guard = db.lock().unwrap();
            let saved_arcs = guard.list_arcs("s", Some(2), None, false).unwrap();
            for arc in &saved_arcs {
                for blk in &arc.blocks {
                    assert!(
                        audit_tier_pronouns(&blk.summary).is_empty(),
                        "unexpected pronoun in Tier 2 summary: {}",
                        blk.summary
                    );
                }
            }
        }

        // Verify physical prompt isolation across every call!
        let calls = provider.calls();
        let minji_prompt = &calls[0].prompt.messages[1].content;
        let group_prompt = &calls[1].prompt.messages[1].content;
        let yuna_prompt = &calls[2].prompt.messages[1].content;

        assert!(minji_prompt.contains("cozy cafe"));
        assert!(
            !minji_prompt.contains("Busan"),
            "Minji's compression prompt MUST NOT contain Yuna's Busan secret"
        );

        assert!(group_prompt.contains("dinner"));
        assert!(!group_prompt.contains("Busan") && !group_prompt.contains("cozy cafe"));

        assert!(yuna_prompt.contains("Busan"));
        assert!(
            !yuna_prompt.contains("cozy cafe"),
            "Yuna's compression prompt MUST NOT contain Minji's cafe episode"
        );

        // Verify DB visibility reflects strict isolation.
        let guard = db.lock().unwrap();
        let minji_hist = guard.effective_story_history("s", &["a", "minji"], None).unwrap();
        assert!(minji_hist.iter().all(|h| !h.summary.contains("Busan")));
        // Minji gets Tier 2 for cafe + fallback Tier 1 for Group Dinner (since group scope failed to compress!).
        assert_eq!(minji_hist.len(), 2);
        assert!(minji_hist.iter().any(|h| h.tier == 2 && h.summary.contains("cafe")));
        assert!(minji_hist.iter().any(|h| h.tier == 1 && h.summary.contains("dinner")));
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
    async fn s7b_end_to_end_compress_tier1_to_tier3_cascade_stale_fallback_and_midflight_guard() {
        let mut store = Store::in_memory().unwrap();
        store.add_person("a", "persona", "User").unwrap();
        store.add_person("b", "character", "Yuna").unwrap();
        store.create_story("s", "Story", ClockDriver::Manual, "2026-12-01T10:00:00Z").unwrap();

        let s1 = store
            .append(
                "s",
                NewEvent::new("2026-12-01T10:00:00Z", "scene", "message", "Bookstore meeting", &["a", "b"]).actor("a"),
            )
            .unwrap();
        let s2 = store
            .append(
                "s",
                NewEvent::new("2026-12-02T10:00:00Z", "scene", "message", "Coffee chat", &["a", "b"]).actor("a"),
            )
            .unwrap();
        let s3 = store
            .append(
                "s",
                NewEvent::new("2026-12-03T10:00:00Z", "scene", "message", "Park walk", &["a", "b"]).actor("a"),
            )
            .unwrap();

        store
            .record_episode("s", s1, s1, "2026-12-01", "Ep1", "Met at bookstore.", &[], &["a", "b"], "e1", false)
            .unwrap();
        store
            .record_episode("s", s2, s2, "2026-12-02", "Ep2", "Had coffee.", &[], &["a", "b"], "e2", false)
            .unwrap();
        store
            .record_episode("s", s3, s3, "2026-12-03", "Ep3", "Walked in park.", &[], &["a", "b"], "e3", false)
            .unwrap();

        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let http = reqwest::Client::new();
        let profile = test_profile();

        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([
            ScriptedReply::text(json!({ "title": "Arc 1", "summary": "Arc1: Bookstore and coffee.", "quotes": [] }).to_string()),
            ScriptedReply::text(json!({ "title": "Arc 2", "summary": "Arc2: Park walk.", "quotes": [] }).to_string()),
            ScriptedReply::text(json!({ "title": "Full Chronicle", "summary": "Chronicle: Bookstore, coffee, park.", "quotes": [] }).to_string()),
        ])));

        // Compress [s1..=s2] -> Arc 1, [s3..=s3] -> Arc 2, [s1..=s3] -> Chronicle (Tier 3).
        let r1 = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "a1",
                story_id: "s",
                start_seq: s1,
                end_seq: s2,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(r1.saved_blocks, 1);

        let r2 = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "a2",
                story_id: "s",
                start_seq: s3,
                end_seq: s3,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(r2.saved_blocks, 1);

        let r3 = compress_arcs_to_chronicle(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "c1",
                story_id: "s",
                start_seq: s1,
                end_seq: s3,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(r3.tier, 3);
        assert_eq!(r3.saved_blocks, 1);

        // Before edit: effective history is the single Tier 3 Chronicle.
        {
            let guard = db.lock().unwrap();
            let before = guard.effective_story_history("s", &["a", "b"], None).unwrap();
            assert_eq!(before.len(), 1);
            assert_eq!(before[0].tier, 3);
        }

        // Edit original event #1 -> cascades stale through Tier 1 Ep1 -> Tier 2 Arc1 -> Tier 3 Chronicle!
        {
            let mut guard = db.lock().unwrap();
            guard.edit("s", s1, "Met at library instead").unwrap();
            let after = guard.effective_story_history("s", &["a", "b"], None).unwrap();
            // Zero extra AI calls: falls back to valid Ep2 (Tier 1) + Arc2 (Tier 2).
            assert_eq!(after.len(), 2);
            assert_eq!(after[0].tier, 1);
            assert_eq!(after[0].summary, "Had coffee.");
            assert_eq!(after[1].tier, 2);
            assert_eq!(after[1].summary, "Arc2: Park walk.");
        }
        assert_eq!(provider.call_count(), 3, "cascade invalidation & fallback MUST trigger 0 AI calls");

        // Mid-flight stale guard test: edit event #2 while Tier 2 compression for s2 is running!
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let slow: &'static SlowProvider = Box::leak(Box::new(SlowProvider {
            started: started.clone(),
            release: release.clone(),
            reply: json!({ "title": "Stale Arc", "summary": "Should never commit.", "quotes": [] }).to_string(),
        }));
        let db_bg = db.clone();
        let mutator = tokio::spawn(async move {
            started.notified().await;
            db_bg.lock().unwrap().edit("s", s2, "Tea chat instead").unwrap();
            release.notify_one();
        });

        let stale_report = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            slow,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "midflight",
                story_id: "s",
                start_seq: s2,
                end_seq: s2,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: false,
            },
        )
        .await
        .unwrap();
        mutator.await.unwrap();

        assert!(stale_report.aborted_stale, "mid-flight edit MUST abort committing stale arc");
        assert_eq!(stale_report.saved_blocks, 0);
        assert!(stale_report.arc_id.is_none());
    }

    #[tokio::test]
    async fn threshold_gate_blocks_premature_tier2_and_tier3_compression() {
        let mut store = Store::in_memory().unwrap();
        store.add_person("a", "persona", "User").unwrap();
        store.add_person("yuna", "character", "Yuna").unwrap();
        store.create_story("s", "Gate", ClockDriver::Manual, "2026-12-01T10:00:00Z").unwrap();

        // 4 episodes across 4 days (<5 episodes AND <7 days): MUST NOT trigger Tier 2!
        let mut seqs = Vec::new();
        for day in 1..=4 {
            let date = format!("2026-12-{day:02}");
            let s = store
                .append(
                    "s",
                    NewEvent::new(&format!("{date}T10:00:00Z"), "scene", "message", &format!("Day {day}"), &["a", "yuna"]).actor("a"),
                )
                .unwrap();
            store
                .record_episode(
                    "s",
                    s,
                    s,
                    &date,
                    &format!("Ep{day}"),
                    &format!("User and Yuna met on {date}."),
                    &[],
                    &["a", "yuna"],
                    "h",
                    false,
                )
                .unwrap();
            seqs.push(s);
        }

        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let http = reqwest::Client::new();
        let profile = test_profile();
        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([
            ScriptedReply::text(json!({ "title": "Week 1 Arc", "summary": "User and Yuna met five times.", "quotes": [] }).to_string()),
            ScriptedReply::text(json!({ "title": "Month Chronicle", "summary": "User and Yuna grew close over four arcs.", "quotes": [] }).to_string()),
        ])));

        let blocked_t2 = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "gate-t2-early",
                story_id: "s",
                start_seq: seqs[0],
                end_seq: *seqs.last().unwrap(),
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(blocked_t2.saved_blocks, 0);
        assert_eq!(provider.call_count(), 0, "4 episodes (<5 and <7d) must trigger 0 AI calls");

        // Add 5th episode -> now >= 5 episodes, Tier 2 triggers!
        let s5 = {
            let mut guard = db.lock().unwrap();
            let s = guard
                .append(
                    "s",
                    NewEvent::new("2026-12-05T10:00:00Z", "scene", "message", "Day 5", &["a", "yuna"]).actor("a"),
                )
                .unwrap();
            guard
                .record_episode("s", s, s, "2026-12-05", "Ep5", "User and Yuna met on day 5.", &[], &["a", "yuna"], "h5", false)
                .unwrap();
            s
        };
        let ok_t2 = compress_episodes_to_arc(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "gate-t2-ok",
                story_id: "s",
                start_seq: seqs[0],
                end_seq: s5,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(ok_t2.saved_blocks, 1);
        assert_eq!(provider.call_count(), 1);

        // Add 2 more Tier 2 arcs (total = 3 arcs < 4): MUST NOT trigger Tier 3!
        {
            let mut guard = db.lock().unwrap();
            for i in 2..=3 {
                guard
                    .record_arc(
                        "s",
                        2,
                        s5 + i,
                        s5 + i,
                        "2026-12-10",
                        "2026-12-12",
                        &format!("Arc {i}"),
                        &[NewArcBlock {
                            witnesses: &["a", "yuna"],
                            summary: "User and Yuna shared another week.",
                            quotes: &[],
                            source_hash: "x",
                            source_edges: &[],
                            event_seqs: &[],
                        }],
                        false,
                    )
                    .unwrap();
            }
        }
        let blocked_t3 = compress_arcs_to_chronicle(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "gate-t3-early",
                story_id: "s",
                start_seq: 1,
                end_seq: 100,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(blocked_t3.saved_blocks, 0);
        assert_eq!(provider.call_count(), 1, "3 arcs (<4) must trigger 0 AI calls for Tier 3");

        // Add 4th Tier 2 arc -> Tier 3 triggers!
        {
            let mut guard = db.lock().unwrap();
            guard
                .record_arc(
                    "s",
                    2,
                    s5 + 4,
                    s5 + 4,
                    "2026-12-20",
                    "2026-12-25",
                    "Arc 4",
                    &[NewArcBlock {
                        witnesses: &["a", "yuna"],
                        summary: "User and Yuna celebrated winter together.",
                        quotes: &[],
                        source_hash: "y",
                        source_edges: &[],
                        event_seqs: &[],
                    }],
                    false,
                )
                .unwrap();
        }
        let ok_t3 = compress_arcs_to_chronicle(
            db.clone(),
            &tasks,
            provider,
            &http,
            &profile,
            "",
            CompressParams {
                request_id_prefix: "gate-t3-ok",
                story_id: "s",
                start_seq: 1,
                end_seq: 100,
                run_by: RunBy::Auto,
                max_output_tokens: DEFAULT_COMPRESS_MAX_TOKENS,
                enforce_thresholds: true,
            },
        )
        .await
        .unwrap();
        assert_eq!(ok_t3.tier, 3);
        assert_eq!(ok_t3.saved_blocks, 1);
        assert_eq!(provider.call_count(), 2);
    }
}
