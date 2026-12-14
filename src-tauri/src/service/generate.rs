use std::collections::BTreeSet;

use crate::service::regex_scripts::{self, Processor, RegexPlacement};
use serde_json::Value;
use story::{Event, LibraryItem, Person, Store};
use tavern::{LoreEntry, Preset};

mod context;
pub mod snapshot;
use context::SystemParts;
pub use context::{plan_four_buckets, provider_min_cache_tokens, BudgetPlan, ContextCacheDiag, ContextUsage};
pub use snapshot::{CompletionSaved, GenerationSnapshot, Stale};

use crate::models::ai_service::{ChatOptions, PromptMessage, PromptMessageItem, PromptRole};

pub struct GenerateContext<'a> {
    pub db: std::sync::Arc<std::sync::Mutex<Store>>,
    pub tasks: &'a crate::task::TaskManager,
    pub provider: &'static dyn crate::adapter::AiProvider,
    pub http: &'a reqwest::Client,
    pub profile: &'a crate::models::ai_service::ApiProfiles,
    pub credential: &'a str,
    pub on_delta: Box<dyn FnMut(&str) + Send + 'static>,
}

pub struct Resources {
    pub viewers: Vec<String>,
    pub events: Vec<Event>,
    pub preset: Option<Preset>,
    pub preset_id: Option<String>,
    pub preset_name: Option<String>,
    pub profile: Option<story::ProviderProfile>,
    pub scripts: Processor,
    pub note: Option<(String, u32)>,
    pub lorebooks: Vec<tavern::Lorebook>,
    pub people: Vec<Person>,
    pub phone_enabled: bool,
    pub memory_enabled: bool,
}

pub fn generate(ctx: GenerateContext<'_>, request: &GenerateRequest) -> story::Result<(crate::task::TaskHandle, PromptMessage)> {
    let now = chrono::Utc::now().to_rfc3339();
    let (prompt, snap, turn_seq) = {
        let store = ctx.db.lock().map_err(|_| story::Error::LockPoisoned)?;
        let (prompt, _usage, window) = assemble_scene_with_window(&store, request, true)?;
        let turn_seq = window.last().map_or(0, |e| e.seq);
        let snap = snapshot::capture(&store, request, &window, &now)?;
        (prompt, snap, turn_seq)
    };
    // E4: enforce max 1 main AI call per `(story, turn_seq)` for new normal sends (reattaching same request_id is allowed).
    let already_exists = ctx.tasks.get(&request.request_id)?.is_some();
    if !already_exists && request.variant.is_none() && turn_seq > 0 {
        ctx.tasks.check_and_record_turn_call(&request.story, turn_seq, "scene")?;
    }
    let call = crate::adapter::ProviderCall {
        http: ctx.http,
        profile: ctx.profile,
        credential: ctx.credential,
    };
    let handle = ctx.tasks.start(
        crate::task::Request {
            id: &request.request_id,
            story: &request.story,
            kind: "scene",
            run_by: story::RunBy::User,
        },
        ctx.provider,
        &call,
        &prompt,
        ctx.on_delta,
    )?;
    if let Ok(snap_json) = serde_json::to_string(&snap) {
        if let Ok(mut store) = ctx.db.lock() {
            let _ = store.set_task_snapshot(&request.request_id, &snap_json);
        }
    }
    Ok((handle, prompt))
}

pub fn assemble_request(store: &Store, request: &GenerateRequest) -> story::Result<PromptMessage> {
    Ok(assemble_scene_with_window(store, request, false)?.0)
}

pub fn context_usage(store: &Store, request: &GenerateRequest) -> story::Result<ContextUsage> {
    Ok(assemble_scene_with_window(store, request, false)?.1)
}

const SCENE_MEMORY_BUDGET: usize = 2_500;

/// Builds Zone 1 frozen closed history (up to `compressed_through_seq`) using fixed absolute
/// `[YYYY-MM-DD]` dates ONLY — never relative dates, never reordered during a Cache Epoch (S11-A/B).
fn build_zone1_history(store: &Store, story_id: &str, viewers: &[&str], compressed_through_seq: i64, max_tokens: u32) -> story::Result<String> {
    if compressed_through_seq <= 0 || max_tokens == 0 || viewers.is_empty() {
        return Ok(String::new());
    }
    let history = store.effective_story_history(story_id, viewers, None)?;
    let mut lines = Vec::new();
    let mut used = 0u32;
    for entry in history {
        if entry.end_seq > compressed_through_seq {
            continue;
        }
        let tier_tag = match entry.tier {
            3 => "Chronicle",
            2 => "Arc",
            _ => "Episode",
        };
        let line = format!("[{} · {}] {}: {}", entry.date_label, tier_tag, entry.title, entry.summary);
        let tok = context::tokens(&line) + 1;
        if used.saturating_add(tok) > max_tokens {
            break;
        }
        used = used.saturating_add(tok);
        lines.push(line);
    }
    if lines.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("<story_history epoch_frozen=\"true\">\n{}\n</story_history>", lines.join("\n")))
    }
}

fn assemble_scene_with_window(store: &Store, request: &GenerateRequest, enforce_limit: bool) -> story::Result<(PromptMessage, ContextUsage, Vec<Event>)> {
    let data = resources(store, request)?;
    let registry = crate::service::prompts::PromptRegistry::from_store(store)?;
    let build = |events: &[Event], zone1_history: &str, memory: &str| {
        assemble(
            AssemblyInput {
                preset: data.preset.as_ref(),
                lorebooks: &data.lorebooks,
                people: &data.people,
                events,
                speakers: &request.speakers,
                persona: &request.viewer_persona,
                channel: &request.channel,
                zone1_history,
                memory,
                phone_enabled: data.phone_enabled,
                memory_enabled: data.memory_enabled,
                generation: generation_type(request.variant),
            },
            &registry,
            &data.scripts,
            data.note.as_ref(),
        )
    };
    let limit = context::context_limit(data.preset.as_ref());
    let reserved = options(data.preset.as_ref()).max_tokens.unwrap_or_default();
    let budget = if limit == u32::MAX { u32::MAX } else { limit.saturating_sub(reserved) };
    let base_tokens = build(&[], "", "").0.total_tokens() as u32;

    // Separate current trailing user input (mandatory) from preceding history messages for disjoint 4-bucket planning.
    let has_trailing_user = data.events.last().is_some_and(|e| e.actor.as_deref() == Some(request.viewer_persona.as_str()));
    let current_user_tokens = if has_trailing_user {
        data.events.last().map_or(0, |e| context::tokens(&e.body) + 4)
    } else {
        0
    };
    let prior_events = if has_trailing_user {
        &data.events[..data.events.len().saturating_sub(1)]
    } else {
        &data.events[..]
    };
    let prior_msg_tokens: Vec<u32> = prior_events.iter().map(|e| context::tokens(&e.body) + 4).collect();

    let plan_res = context::plan_four_buckets(limit, reserved, base_tokens, current_user_tokens, 0, 0, &prior_msg_tokens);
    let plan = match plan_res {
        Ok(p) => Some(p),
        Err(err) if enforce_limit => return Err(err),
        Err(_) => None,
    };

    let epoch_state = store.cache_epoch_state(&request.story).ok();
    let compressed_through = epoch_state.as_ref().map_or(0, |s| s.compressed_through_seq);
    let viewer_refs = data.viewers.iter().map(String::as_str).collect::<Vec<_>>();
    let zone1_history = if data.memory_enabled && compressed_through > 0 {
        let cap = plan.map_or(context::BUCKET3_HISTORY_MAX_TOKENS, |p| p.bucket3_history_cap);
        build_zone1_history(store, &request.story, &viewer_refs, compressed_through, cap)?
    } else {
        String::new()
    };

    let base_with_z1 = build(&[], &zone1_history, "").0.total_tokens() as u32;
    let initial_kept = history_within(&data.events, base_with_z1, budget);
    let initial_window = &data.events[data.events.len() - initial_kept..];
    let exclude_from_seq = initial_window.first().map(|event| event.seq);
    let zone2_budget_chars = plan.map_or(SCENE_MEMORY_BUDGET, |p| {
        // Approximate 1 token ~= 3 chars (safe upper bound for mixed Korean/English) capped at SCENE_MEMORY_BUDGET.
        ((p.bucket2_dynamic_cap as usize).saturating_mul(3)).min(SCENE_MEMORY_BUDGET)
    });
    let memory = if data.memory_enabled {
        let speaker_refs = request.speakers.iter().map(String::as_str).collect::<Vec<_>>();
        let query = data.events.last().map_or("", |event| event.body.as_str());
        let through = request
            .variant
            .map_or(i64::MAX, |(seq, action)| if action == Variant::Continue { seq } else { seq.saturating_sub(1) });
        store
            .scene_memory_block(
                &request.story,
                &speaker_refs,
                &viewer_refs,
                query,
                zone2_budget_chars,
                through,
                exclude_from_seq,
            )?
            .text
    } else {
        memory_slot(&EmptyMemory, &data.viewers, &data.events)
    };
    let fixed_with_memory = build(&[], &zone1_history, &memory).0.total_tokens() as u32;
    let kept = history_within(&data.events, fixed_with_memory, budget);
    let kept_slice = &data.events[data.events.len() - kept..];
    let (prompt, parts) = build(kept_slice, &zone1_history, &memory);
    let usage = ContextUsage::from_prompt(store, &request.story, &prompt, parts, &data);
    let window_events = kept_slice.to_vec();
    Ok((prompt, usage, window_events))
}

pub fn save_completion_checked(store: &mut Store, request: &GenerateRequest, task: &story::Task, at: &str) -> story::Result<CompletionSaved> {
    if task.state != story::TaskState::Completed || task.draft.trim().is_empty() {
        return Ok(CompletionSaved::Saved(None));
    }
    let stored_snapshot = store.task(&task.id)?.and_then(|t| t.snapshot).or_else(|| task.snapshot.clone());
    if let Some(raw) = stored_snapshot {
        if let Ok(snap) = serde_json::from_str::<GenerationSnapshot>(&raw) {
            if let Some(stale) = snapshot::check(store, &snap, at)? {
                store.hold_task(&task.id, stale.as_str())?;
                return Ok(CompletionSaved::Held(stale));
            }
        }
    }
    let seq = save_completion(store, request, task, at)?;
    Ok(CompletionSaved::Saved(seq))
}

pub fn commit_held_draft(store: &mut Store, task_id: &str, at: &str) -> story::Result<Option<i64>> {
    let task = store.task(task_id)?.ok_or(story::Error::MissingEvent)?;
    let raw = task.snapshot.as_deref().ok_or(story::Error::MissingEvent)?;
    let snap: GenerationSnapshot = serde_json::from_str(raw).map_err(|_| story::Error::MissingEvent)?;
    let request = snap.to_request(task.id.clone());
    let seq = save_completion(store, &request, &task, at)?;
    store.clear_held_task(task_id)?;
    Ok(seq)
}

pub fn save_completion(store: &mut Store, request: &GenerateRequest, task: &story::Task, at: &str) -> story::Result<Option<i64>> {
    if task.state != story::TaskState::Completed || task.draft.trim().is_empty() {
        return Ok(None);
    }
    let data = resources(store, request)?;
    let body = data.scripts.stored(&task.draft, RegexPlacement::AiOutput, false);
    let (mut body, tags) = crate::service::tags::scan(&body, store.plugin_enabled("phone")?, store.plugin_enabled("memory")?, &data.people);
    if let Some((seq, variant)) = request.variant {
        let previous = latest_ai_event(store, &request.story, &request.viewer_persona, seq)?;
        if variant == Variant::Continue {
            body = format!("{}{}", previous.body, body);
        }
    }
    let user = data.people.iter().find(|p| p.id == request.viewer_persona).map_or("", |p| p.name.as_str());
    let (body, lint) = crate::service::lint::apply(store, body, user)?;
    if let Some((seq, variant)) = request.variant {
        match variant {
            Variant::Regenerate => store.replace_reply(&request.story, seq, &body, lint)?,
            Variant::Swipe | Variant::Continue => store.push_reply(&request.story, seq, &body, lint)?,
        }
        return Ok(Some(seq));
    }
    let actor = request.speakers.first().unwrap_or(&request.viewer_persona);
    let audience = &data.viewers;
    let refs: Vec<&str> = audience.iter().map(String::as_str).collect();
    let memory_used = if store.plugin_enabled("memory")? {
        let speaker_refs: Vec<&str> = request.speakers.iter().map(String::as_str).collect();
        let query = data.events.last().map_or("", |event| event.body.as_str());
        let exclude_from_seq = data.events.first().map(|event| event.seq);
        store
            .scene_memory_block(&request.story, &speaker_refs, &refs, query, SCENE_MEMORY_BUDGET, i64::MAX, exclude_from_seq)?
            .used
    } else {
        Vec::new()
    };
    let mut meta = serde_json::json!({"candidates": [body], "chosen": 0, "memory_used": memory_used});
    if let Some(lint) = lint {
        meta["lint"] = lint;
    }
    if !tags.is_empty() {
        meta["extractedTags"] = serde_json::json!(tags.iter().map(|t| t.kind.clone()).collect::<Vec<_>>());
    }
    let mut event = story::NewEvent::new(at, &request.channel, "message", &body, &refs).actor(actor);
    event.meta = meta;
    let tag_audiences = tags
        .iter()
        .map(|tag| {
            if tag.channel.starts_with("dm:") {
                vec![tag.actor.clone().unwrap_or_default(), request.viewer_persona.clone()]
            } else {
                audience.clone()
            }
        })
        .collect::<Vec<_>>();
    let tag_refs = tag_audiences
        .iter()
        .map(|people| people.iter().map(String::as_str).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut bundle = vec![event];
    let mut notes_to_apply: Vec<(String, String, String, String)> = Vec::new();
    for (tag, audience) in tags.iter().zip(&tag_refs) {
        if tag.kind == "note" {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&tag.body) {
                if let (Some(k), Some(key), Some(body_txt)) = (
                    v.get("kind").and_then(Value::as_str),
                    v.get("key").and_then(Value::as_str),
                    v.get("body").and_then(Value::as_str),
                ) {
                    let status = v.get("status").and_then(Value::as_str).unwrap_or("active");
                    notes_to_apply.push((k.to_owned(), key.to_owned(), status.to_owned(), body_txt.to_owned()));
                }
            }
        } else {
            bundle.push(story::NewEvent::new(at, &tag.channel, &tag.kind, &tag.body, audience));
        }
    }
    let first_seq = store.append_bundle(&request.story, bundle)?.first().copied();
    for (kind, key, status, body_txt) in notes_to_apply {
        let _ = store.upsert_short_term_note(&request.story, &kind, &key, &body_txt, &status, first_seq, None, false);
    }
    Ok(first_seq)
}

/// 컨텍스트 예산을 재기 전에 살펴볼 최근 사건 수(아주 긴 이야기에서 토큰 세기 비용을 막는다)
const HISTORY_SCAN: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Regenerate,
    Swipe,
    Continue,
}

#[derive(Debug, Clone)]
pub struct GenerateRequest {
    pub request_id: String,
    pub story: String,
    pub channel: String,
    pub speakers: Vec<String>,
    pub viewer_persona: String,
    pub variant: Option<(i64, Variant)>,
}

impl GenerateRequest {
    pub fn scene(store: &Store, info: &story::StoryInfo, request_id: String) -> story::Result<Self> {
        Ok(Self {
            request_id,
            story: info.id.clone(),
            channel: "scene".into(),
            speakers: store.scene_people(info)?,
            viewer_persona: info.persona.clone().ok_or(story::Error::InvalidPresence)?,
            variant: None,
        })
    }
}

pub trait MemoryBlock {
    fn build(&self, _viewers: &[String], _view: &[Event]) -> String {
        String::new()
    }
}

#[derive(Default)]
pub struct EmptyMemory;
impl MemoryBlock for EmptyMemory {}

#[derive(Debug, Clone)]
pub struct AssemblyInput<'a> {
    pub preset: Option<&'a Preset>,
    pub lorebooks: &'a [tavern::Lorebook],
    pub people: &'a [Person],
    pub events: &'a [Event],
    pub speakers: &'a [String],
    pub persona: &'a str,
    pub channel: &'a str,
    /// Epoch-frozen Zone 1 closed story history (fixed absolute dates `[YYYY-MM-DD]` only).
    pub zone1_history: &'a str,
    pub memory: &'a str,
    pub phone_enabled: bool,
    pub memory_enabled: bool,
    /// 프리셋 블록의 triggers와 맞추는 생성 종류: normal / continue / regenerate / swipe
    pub generation: &'a str,
}

pub fn view(store: &Store, request: &GenerateRequest) -> story::Result<(Vec<String>, Vec<Event>)> {
    let viewers: Vec<String> = request
        .speakers
        .iter()
        .cloned()
        .chain(std::iter::once(request.viewer_persona.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let refs: Vec<&str> = viewers.iter().map(String::as_str).collect();
    let mut events = store.view(&request.story, &refs)?;
    if let Some((seq, variant)) = request.variant {
        if variant == Variant::Continue {
            events.retain(|event| event.seq <= seq);
        } else {
            events.retain(|event| event.seq < seq);
        }
    }
    events.retain(|event| event.channel == request.channel);
    events.retain(|event| !matches!(event.kind.as_str(), "image" | "bookmark" | "presence"));
    if events.len() > HISTORY_SCAN {
        events.drain(..events.len() - HISTORY_SCAN);
    }
    Ok((viewers, events))
}

pub fn edit_scene_message(store: &mut Store, story: &str, seq: i64, content: &str) -> story::Result<()> {
    let info = store.story_info(story)?.ok_or(story::Error::MissingStory)?;
    let mut request = GenerateRequest::scene(store, &info, String::new())?;
    let event = store
        .story_events(story, &request.viewer_persona)?
        .into_iter()
        .find(|e| e.seq == seq && e.kind == "message")
        .ok_or(story::Error::MissingEvent)?;
    let audience = store.event_audience(story, seq)?;
    request.speakers = info.people.into_iter().filter(|id| audience.contains(id)).collect();
    let placement = if event.actor.as_ref() == Some(&request.viewer_persona) {
        RegexPlacement::UserInput
    } else {
        RegexPlacement::AiOutput
    };
    let body = resources(store, &request)?.scripts.stored(content, placement, true);
    store.edit(story, seq, &body)
}

pub fn latest_ai_event(store: &Store, story_id: &str, persona: &str, seq: i64) -> story::Result<Event> {
    let line = store.story_events(story_id, persona)?;
    let latest = line
        .iter()
        .rev()
        .find(|event| !event.deleted && event.channel == "scene" && event.kind == "message" && event.actor.as_deref().is_some_and(|actor| actor != persona))
        .map(|event| event.seq);
    match (latest, line.into_iter().find(|event| event.seq == seq && !event.deleted)) {
        (Some(latest_seq), Some(target)) if latest_seq == seq => Ok(target),
        _ => Err(story::Error::MissingEvent),
    }
}

pub fn memory_slot(memory: &dyn MemoryBlock, viewers: &[String], events: &[Event]) -> String {
    memory.build(viewers, events)
}

fn assemble(
    input: AssemblyInput<'_>,
    registry: &crate::service::prompts::PromptRegistry,
    scripts: &Processor,
    note: Option<&(String, u32)>,
) -> (PromptMessage, SystemParts) {
    let mut counts = SystemParts::default();
    let persona = input.people.iter().find(|p| p.id == input.persona);
    let mut parts = Vec::new();
    let style = match input.channel.split_once(':').map_or(input.channel, |(prefix, _)| prefix) {
        "dm" => "channel.dm",
        "group" => "channel.group",
        "call" => "channel.call",
        "feed" => "channel.feed",
        _ => "channel.scene",
    };
    if let Some(text) = registry.get(style) {
        parts.push(text.to_string());
    }
    if input.phone_enabled {
        for key in ["plugin.phone.tags", "plugin.phone.scene"] {
            if let Some(text) = registry.get(key) {
                counts.plugins += context::tokens(text);
                parts.push(text.to_string());
            }
        }
    }
    if input.memory_enabled {
        if let Some(text) = registry.get("plugin.memory.tags") {
            counts.plugins += context::tokens(text);
            parts.push(text.to_string());
        }
    }
    if input.channel == "scene" && input.people.iter().any(|p| p.kind == "cast") {
        if let Some(rule) = registry.get("channel.scene.cast") {
            let names = input
                .speakers
                .iter()
                .filter_map(|id| input.people.iter().find(|p| p.id == *id))
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>();
            parts.push(rule.replace("{{present}}", &names.join(", ")));
        }
    }
    let char_name = input
        .speakers
        .first()
        .and_then(|id| input.people.iter().find(|p| p.id == *id))
        .map_or("", |p| p.name.as_str());
    let user_name = persona.map_or("", |p| p.name.as_str());
    let mac = |text: &str| macros(text, char_name, user_name);
    let persona_card = persona.map(|p| format!("{}\n{}", p.name, mac(&card_text(&p.card))));
    let speakers = input
        .speakers
        .iter()
        .filter_map(|id| input.people.iter().find(|p| p.id == *id))
        .collect::<Vec<_>>();
    let speaker_cards = speakers.iter().map(|p| format!("{}\n{}", p.name, mac(&card_text(&p.card)))).collect::<Vec<_>>();
    let examples = speakers
        .iter()
        .filter_map(|p| p.card["mes_example"].as_str())
        .map(&mac)
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let recent_text = input.events.iter().map(|e| e.body.as_str()).collect::<Vec<_>>().join("\n");
    let mut constant_entries: Vec<&LoreEntry> = input
        .lorebooks
        .iter()
        .flat_map(|book| book.entries.iter())
        .filter(|e| e.enabled && e.constant)
        .collect();
    constant_entries.sort_by(|a, b| (a.priority, &a.comment, &a.content).cmp(&(b.priority, &b.comment, &b.content)));
    let constant_lore = constant_entries.into_iter().map(|e| scripts.lore(&e.content)).collect::<Vec<_>>().join("\n\n");

    let mut keyword_entries: Vec<&LoreEntry> = input
        .lorebooks
        .iter()
        .flat_map(|book| book.entries.iter())
        .filter(|e| e.enabled && !e.constant && lore_matches(e, &recent_text))
        .collect();
    keyword_entries.sort_by(|a, b| (a.priority, &a.comment, &a.content).cmp(&(b.priority, &b.comment, &b.content)));
    let keyword_lore = keyword_entries.into_iter().map(|e| scripts.lore(&e.content)).collect::<Vec<_>>().join("\n\n");

    let constant_lore_tokens = context::tokens(&constant_lore);
    let keyword_lore_tokens = context::tokens(&keyword_lore);
    let mut history = Some(
        input
            .events
            .iter()
            .enumerate()
            .map(|(i, event)| {
                let (role, placement) = if event.actor.as_ref().is_some_and(|a| input.speakers.contains(a)) {
                    (PromptRole::Assistant, RegexPlacement::AiOutput)
                } else {
                    (PromptRole::User, RegexPlacement::UserInput)
                };
                message(role, scripts.history(&event.body, placement, input.events.len() - 1 - i))
            })
            .collect::<Vec<_>>(),
    );

    let (mut persona_placed, mut speakers_placed, mut lore_placed, mut memory_placed) = (false, false, false, false);
    let mut history_placed = false;
    let mut body = Vec::new();
    let mut in_chat = Vec::new();
    if let Some(preset) = input.preset {
        let mut blocks = preset
            .blocks
            .iter()
            .filter(|b| b.enabled && trigger_matches(&b.triggers, input.generation))
            .collect::<Vec<_>>();
        blocks.sort_by_key(|b| b.sort_order);
        for block in &blocks {
            if block.position == "in_chat" {
                let content = mac(&block.content);
                if !content.trim().is_empty() {
                    in_chat.push((block.depth.max(0) as usize, message(block_role(&block.role), content)));
                }
            }
        }
        for block in blocks.into_iter().filter(|b| b.position != "in_chat") {
            let role = block_role(&block.role);
            match block.identifier.to_ascii_lowercase().replace('_', "").as_str() {
                "personadescription" => {
                    if let Some(card) = persona_card.as_ref().filter(|_| !persona_placed) {
                        body.push(message(role, card.clone()));
                    }
                    persona_placed = true;
                }
                "chardescription" => {
                    if !speakers_placed && !speaker_cards.is_empty() {
                        body.push(message(role, speaker_cards.join("\n\n")));
                    }
                    speakers_placed = true;
                }
                "dialogueexamples" | "mesexamples" => {
                    if !examples.is_empty() {
                        body.push(message(role, examples.clone()));
                    }
                }
                "worldinfo" | "worldinfobefore" | "worldinfoafter" => {
                    if !lore_placed && !constant_lore.is_empty() {
                        counts.world_info += constant_lore_tokens;
                        body.push(message(role, constant_lore.clone()));
                    }
                    lore_placed = true;
                }
                "memory" | "storymemory" => {
                    if !memory_placed && !input.memory.trim().is_empty() {
                        counts.plugins += context::tokens(input.memory);
                        if !history_placed {
                            counts.memory_before_chat = true;
                        }
                        body.push(message(role, input.memory.to_string()));
                    }
                    memory_placed = true;
                }
                "chathistory" => {
                    if let Some(history) = history.take() {
                        body.extend(interleave_in_chat(history, std::mem::take(&mut in_chat)));
                        history_placed = true;
                    }
                }
                _ => {
                    let content = mac(&block.content);
                    if !content.trim().is_empty() {
                        body.push(message(role, content));
                    }
                }
            }
        }
    }
    if !persona_placed {
        if let Some(card) = persona_card {
            parts.push(card);
        }
    }
    if !speakers_placed {
        parts.extend(speaker_cards);
    }
    if !lore_placed && !constant_lore.is_empty() {
        counts.world_info += constant_lore_tokens;
        parts.push(constant_lore);
    }
    if !input.zone1_history.trim().is_empty() {
        counts.plugins += context::tokens(input.zone1_history);
        parts.push(input.zone1_history.to_owned());
    }
    let mut messages = Vec::new();
    if !parts.is_empty() {
        messages.push(message(PromptRole::System, parts.join("\n\n")));
    }
    messages.extend(body);
    if let Some(history) = history {
        messages.extend(interleave_in_chat(history, in_chat));
    }
    if let (Some((text, depth)), Some(template)) = (note, registry.get("channel.author_note")) {
        // The current user input is already persisted, but isn't part of the preceding history.
        let current = usize::from(messages.last().is_some_and(|m| m.role == PromptRole::User));
        let index = (messages.len() - current).saturating_sub(*depth as usize).max(1);
        messages.insert(index, message(PromptRole::System, template.replace("{{note}}", text)));
    }
    let mut zone2_parts = Vec::new();
    if !keyword_lore.is_empty() {
        counts.world_info += keyword_lore_tokens;
        zone2_parts.push(keyword_lore);
    }
    if !memory_placed && !input.memory.trim().is_empty() {
        counts.plugins += context::tokens(input.memory);
        zone2_parts.push(input.memory.to_string());
    }
    let zone2_insert_index = if !zone2_parts.is_empty() {
        let zone2 = message(PromptRole::System, zone2_parts.join("\n\n"));
        let non_system = messages.iter().filter(|m| m.role != PromptRole::System).count();
        let trailing_user = messages.last().is_some_and(|m| m.role == PromptRole::User);
        if non_system >= 2 && trailing_user {
            let idx = messages.len() - 1;
            messages.insert(idx, zone2);
            Some(idx)
        } else {
            let idx = messages.len();
            messages.push(zone2);
            Some(idx)
        }
    } else {
        None
    };
    for message in &mut messages {
        message.token = i64::from(context::tokens(&message.content)) + 4;
    }
    let prefix_end = zone2_insert_index.unwrap_or_else(|| {
        let trailing_user = usize::from(messages.last().is_some_and(|m| m.role == PromptRole::User));
        messages.len().saturating_sub(trailing_user)
    });
    counts.stable_prefix_tokens = messages[..prefix_end].iter().map(|m| m.token as u32).sum();
    (
        PromptMessage {
            chat_options: options(input.preset),
            messages,
        },
        counts,
    )
}

/// 앱이 쓰는 키가 먼저, 없으면 실리태번 프리셋의 키(1.0 PresetEditor와 같은 순서)
fn setting<'a>(settings: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().map(|k| &settings[*k]).find(|v| !v.is_null())
}

fn options(preset: Option<&Preset>) -> ChatOptions {
    let mut options = ChatOptions::default();
    if let Some(settings) = preset.map(|p| &p.settings) {
        options.temperature = setting(settings, &["temperature", "temp_openai"]).and_then(Value::as_f64).map(|n| n as f32);
        options.max_tokens = setting(settings, &["max_tokens", "maxTokens", "openai_max_tokens"])
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .or(options.max_tokens);
        options.top_p = setting(settings, &["top_p", "topP"]).and_then(Value::as_f64).map(|n| n as f32);
        options.top_k = setting(settings, &["top_k", "topK"])
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
        options.stream = setting(settings, &["stream", "stream_openai", "streaming"])
            .and_then(Value::as_bool)
            .unwrap_or(true);
        options.reasoning_effort = setting(settings, &["reasoning_effort", "reasoningEffort"])
            .and_then(Value::as_str)
            .map(str::to_lowercase)
            .filter(|level| !level.is_empty() && level != "auto");
    }
    options
}

/// 1.0처럼 최근 대화부터 예산 안에서 고른다. 가장 최근 한 개는 늘 넣는다
fn history_within(events: &[Event], fixed: u32, budget: u32) -> usize {
    let mut used = fixed;
    let mut kept = 0;
    for event in events.iter().rev() {
        let cost = context::tokens(&event.body) + 4;
        if kept > 0 && used.saturating_add(cost) > budget {
            break;
        }
        used = used.saturating_add(cost);
        kept += 1;
    }
    kept
}

fn message(role: PromptRole, content: String) -> PromptMessageItem {
    PromptMessageItem {
        role,
        content,
        token: 0,
        images: vec![],
    }
}

fn block_role(role: &str) -> PromptRole {
    match role.to_ascii_lowercase().as_str() {
        "user" => PromptRole::User,
        "assistant" => PromptRole::Assistant,
        _ => PromptRole::System,
    }
}

/// triggers가 비었거나 배열이 아니면 모든 생성에서 쓴다(1.0과 같다)
fn trigger_matches(triggers: &Value, generation: &str) -> bool {
    match triggers.as_array() {
        Some(list) if !list.is_empty() => list.iter().any(|t| t.as_str() == Some(generation)),
        _ => true,
    }
}

fn generation_type(variant: Option<(i64, Variant)>) -> &'static str {
    match variant.map(|(_, v)| v) {
        None => "normal",
        Some(Variant::Continue) => "continue",
        Some(Variant::Regenerate) => "regenerate",
        Some(Variant::Swipe) => "swipe",
    }
}

/// in_chat 블록을 "끝에서 depth번째 메시지 앞"에 끼운다. depth 0 = 맨 끝. 같은 자리는 프리셋 순서.
fn interleave_in_chat(chat: Vec<PromptMessageItem>, in_chat: Vec<(usize, PromptMessageItem)>) -> Vec<PromptMessageItem> {
    let n = chat.len();
    let mut slots: Vec<Vec<PromptMessageItem>> = (0..=n).map(|_| Vec::new()).collect();
    for (depth, item) in in_chat {
        slots[n - depth.min(n)].push(item);
    }
    let mut slots = slots.into_iter();
    let mut out = Vec::with_capacity(n);
    for msg in chat {
        out.extend(slots.next().unwrap_or_default());
        out.push(msg);
    }
    out.extend(slots.next().unwrap_or_default());
    out
}

/// {{char}}·{{user}}·<bot>·<user> (대소문자·공백 무시)
fn macros(text: &str, char_name: &str, user_name: &str) -> String {
    static MACRO: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\{\{\s*(char|user)\s*\}\}|<(bot|user)>").unwrap());
    MACRO
        .replace_all(text, |m: &regex::Captures<'_>| {
            let key = m.get(1).or(m.get(2)).map_or("", |k| k.as_str());
            if key.eq_ignore_ascii_case("user") {
                user_name.to_owned()
            } else {
                char_name.to_owned()
            }
        })
        .into_owned()
}

fn card_text(card: &Value) -> String {
    [card["description"].as_str(), card["system_prompt_override"].as_str()]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn lore_matches(entry: &LoreEntry, text: &str) -> bool {
    entry.enabled
        && (entry.constant
            || entry.keys.iter().any(|key| text.to_lowercase().contains(&key.to_lowercase()))
                && (entry.secondary_keys.is_empty() || entry.secondary_keys.iter().any(|key| text.to_lowercase().contains(&key.to_lowercase()))))
}

pub fn resources(store: &Store, request: &GenerateRequest) -> story::Result<Resources> {
    let (viewers, events) = view(store, request)?;
    let info = store.story_info(&request.story)?.ok_or(story::Error::MissingStory)?;
    let mut needed_people: Vec<String> = info.people.clone();
    for id in &viewers {
        if !needed_people.contains(id) {
            needed_people.push(id.clone());
        }
    }
    for ev in &events {
        if let Some(actor) = &ev.actor {
            if !needed_people.contains(actor) {
                needed_people.push(actor.clone());
            }
        }
    }
    let people = store.people_for_story(&needed_people)?;
    let items: Vec<LibraryItem> = store.list_library(None)?;
    let settings = store.story_settings(&request.story)?;
    let defaults = store.scene_defaults(&request.story)?;
    let selected = items.iter().find(|item| item.kind == "preset" && Some(&item.id) == defaults.preset.as_ref());
    let preset = selected.and_then(|item| serde_json::from_value::<Preset>(item.data.clone()).ok());
    let host = request.speakers.first().and_then(|id| people.iter().find(|p| &p.id == id));
    let user = people.iter().find(|p| p.id == request.viewer_persona);
    let note = match (host, user) {
        (Some(host), Some(user)) if !settings.author_note.trim().is_empty() => {
            Some((store.expand_author_note(&settings.author_note, host, user)?, settings.author_note_depth))
        }
        _ => None,
    };
    let scripts = Processor::new(
        &regex_scripts::collect(&items, &people),
        preset.as_ref(),
        &request.story,
        &request.speakers,
        host.map_or("", |p| p.name.as_str()),
        user.map_or("", |p| p.name.as_str()),
    );
    let linked_books = people
        .iter()
        .filter(|person| viewers.iter().any(|viewer| viewer == &person.id))
        .flat_map(|person| {
            person
                .meta
                .get("worldInfoIds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .chain(person.meta.get("lorebook").and_then(Value::as_str))
        })
        .chain(settings.lorebooks.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    let lorebooks = items
        .iter()
        .filter(|item| item.kind == "lorebook" && linked_books.contains(item.id.as_str()))
        .filter_map(|item| serde_json::from_value(item.data.clone()).ok())
        .collect();
    Ok(Resources {
        note,
        scripts,
        profile: defaults.profile,
        preset_id: defaults.preset,
        preset_name: selected.map(|item| item.name.clone()),
        viewers,
        events,
        preset,
        lorebooks,
        people,
        phone_enabled: store.plugin_enabled("phone")?,
        memory_enabled: store.plugin_enabled("memory")?,
    })
}

#[cfg(test)]
mod tests {
    mod panel;
    use super::*;
    use crate::{
        adapter::testutil::{profile, ScriptedProvider, ScriptedReply},
        task::TaskManager,
    };
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn block(identifier: &str, role: &str, content: &str, position: &str, depth: i64, triggers: Value) -> tavern::PromptBlock {
        tavern::PromptBlock {
            name: identifier.into(),
            identifier: identifier.into(),
            role: role.into(),
            content: content.into(),
            enabled: true,
            position: position.into(),
            depth,
            sort_order: 0,
            triggers,
            extra: None,
            raw: json!({}),
        }
    }

    fn line(seq: i64, actor: &str, body: &str) -> Event {
        Event {
            story: "s".into(),
            seq,
            at: "2026-12-01T12:00:00Z".into(),
            real_at: "2026-12-01T12:00:00Z".into(),
            channel: "scene".into(),
            kind: "message".into(),
            actor: Some(actor.into()),
            actor_name: None,
            place: None,
            body: body.into(),
            meta: json!({}),
            deleted: false,
            uid: format!("u-{seq}"),
            rev: 1,
        }
    }

    fn assemble_with(blocks: Vec<tavern::PromptBlock>, generation: &str) -> Vec<(PromptRole, String)> {
        let mut blocks = blocks;
        for (i, b) in blocks.iter_mut().enumerate() {
            b.sort_order = i as i64;
        }
        let preset = Preset {
            name: "p".into(),
            settings: json!({}),
            blocks,
            regex: vec![],
            quick_replies: vec![],
            warnings: vec![],
            raw: Value::Null,
        };
        let people = vec![
            Person {
                id: "me".into(),
                kind: "persona".into(),
                name: "포".into(),
                card: json!({"description": "persona card"}),
                meta: json!({}),
            },
            Person {
                id: "yuna".into(),
                kind: "character".into(),
                name: "유나".into(),
                card: json!({"description": "yuna card", "mes_example": "<START>{{char}}: 안녕, {{user}}"}),
                meta: json!({}),
            },
        ];
        let events = vec![
            line(1, "yuna", "first"),
            line(2, "me", "second"),
            line(3, "yuna", "third"),
            line(4, "me", "fourth"),
        ];
        let registry =
            crate::service::prompts::PromptRegistry::with_overrides(std::collections::HashMap::from([("channel.scene".to_string(), "STYLE".to_string())]));
        assemble(
            AssemblyInput {
                preset: Some(&preset),
                lorebooks: &[],
                people: &people,
                events: &events,
                speakers: &["yuna".into()],
                persona: "me",
                channel: "scene",
                zone1_history: "",
                memory: "",
                phone_enabled: false,
                memory_enabled: false,
                generation,
            },
            &registry,
            &Processor::default(),
            None,
        )
        .0
        .messages
        .into_iter()
        .map(|m| (m.role, m.content))
        .collect()
    }

    #[test]
    fn history_is_trimmed_to_the_context_budget_from_the_oldest_and_keeps_the_latest() {
        let events = (1..=10).map(|i| line(i, "me", &"word ".repeat(100))).collect::<Vec<_>>();
        let per = context::tokens(&events[0].body) + 4;
        assert_eq!(history_within(&events, 100, 100 + per * 3), 3, "예산 안의 최근 3개");
        assert_eq!(history_within(&events, 100, u32::MAX), 10);
        assert_eq!(history_within(&events, 5_000, 10), 1, "예산이 모자라도 가장 최근 한 개는 보낸다");
        assert_eq!(history_within(&[], 0, 10), 0);
    }

    #[test]
    fn context_size_zero_means_unlimited_and_unset_means_8192() {
        let preset = |settings: Value| Preset {
            name: "p".into(),
            settings,
            blocks: vec![],
            regex: vec![],
            quick_replies: vec![],
            warnings: vec![],
            raw: Value::Null,
        };
        assert_eq!(context::context_limit(None), 8192);
        assert_eq!(context::context_limit(Some(&preset(json!({})))), 8192);
        assert_eq!(context::context_limit(Some(&preset(json!({"openai_max_context": 0})))), u32::MAX);
        assert_eq!(context::context_limit(Some(&preset(json!({"context_size": 32000})))), 32000);
    }

    #[test]
    fn preset_blocks_keep_their_role_and_order_around_the_chat_history() {
        let out = assemble_with(
            vec![
                block("main", "system", "Write as {{char}} for {{user}}.", "relative", 0, json!([])),
                block("charDescription", "system", "", "relative", 0, json!([])),
                block("dialogueExamples", "system", "", "relative", 0, json!([])),
                block("chatHistory", "system", "", "relative", 0, json!([])),
                block("jailbreak", "user", "[Stay in character]", "relative", 0, json!([])),
            ],
            "normal",
        );
        let texts = out.iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>();
        assert_eq!(texts[0], "STYLE\n\n포\npersona card", "앱 지시와 자리 없는 페르소나는 맨 앞 시스템 메시지");
        assert_eq!(texts[1], "Write as 유나 for 포.", "매크로를 바꾼다");
        assert_eq!(texts[2], "유나\nyuna card");
        assert_eq!(texts[3], "<START>유나: 안녕, 포");
        assert_eq!(&texts[4..8], ["first", "second", "third", "fourth"]);
        assert_eq!(
            out[8],
            (PromptRole::User, "[Stay in character]".to_string()),
            "대화 기록 뒤 블록은 기록 뒤에, 자기 역할로"
        );
    }

    #[test]
    fn in_chat_blocks_sit_at_their_depth_and_triggers_pick_the_generation_kind() {
        let blocks = || {
            vec![
                block("chatHistory", "system", "", "relative", 0, json!([])),
                block("note", "system", "DEPTH-1", "in_chat", 1, json!([])),
                block("onlyContinue", "system", "CONTINUE-ONLY", "relative", 0, json!(["continue"])),
            ]
        };
        let normal = assemble_with(blocks(), "normal");
        let texts = normal.iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>();
        assert_eq!(&texts[1..], ["first", "second", "third", "DEPTH-1", "fourth"]);
        assert!(!texts.contains(&"CONTINUE-ONLY"));
        let cont = assemble_with(blocks(), "continue");
        assert_eq!(cont.last().unwrap().1, "CONTINUE-ONLY");
    }

    #[test]
    fn imported_sillytavern_sampling_keys_reach_the_request_and_app_keys_win() {
        let preset = |settings: Value| Preset {
            name: "p".into(),
            settings,
            blocks: vec![],
            regex: vec![],
            quick_replies: vec![],
            warnings: vec![],
            raw: Value::Null,
        };
        let imported = options(Some(&preset(json!({"temp_openai": 0.7, "openai_max_tokens": 900, "stream_openai": false}))));
        assert_eq!(imported.temperature, Some(0.7));
        assert_eq!(imported.max_tokens, Some(900));
        assert!(!imported.stream);
        let edited = options(Some(&preset(
            json!({"temp_openai": 0.7, "temperature": 1.1, "openai_max_tokens": 900, "max_tokens": 300}),
        )));
        assert_eq!(edited.temperature, Some(1.1));
        assert_eq!(edited.max_tokens, Some(300));
        assert_eq!(
            options(Some(&preset(json!({"reasoning_effort": "High"})))).reasoning_effort.as_deref(),
            Some("high")
        );
        assert_eq!(options(Some(&preset(json!({"reasoningEffort": "auto"})))).reasoning_effort, None);
    }

    fn store() -> Store {
        let mut db = Store::in_memory().unwrap();
        db.add_person("me", "persona", "Me").unwrap();
        db.save_person_card("yuna", "Yuna", &json!({"description":"Yuna card"}), &json!({})).unwrap();
        db.save_person_card("minji", "Minji", &json!({"description":"Minji card"}), &json!({})).unwrap();
        db.create_scene_story(
            &story::StoryInfo {
                pinned: false,
                id: "s".into(),
                title: "Story".into(),
                persona: Some("me".into()),
                people: vec!["yuna".into(), "minji".into()],
                preset: None,
                profile: None,
            },
            "2026-12-01T12:00:00Z",
        )
        .unwrap();
        db
    }

    fn req(id: &str, speaker: &str) -> GenerateRequest {
        GenerateRequest {
            request_id: id.into(),
            story: "s".into(),
            channel: "scene".into(),
            speakers: vec![speaker.into()],
            viewer_persona: "me".into(),
            variant: None,
        }
    }

    #[test]
    fn opening_a_card_and_swiping_greetings_is_local_and_includes_all_cast() {
        let mut db = store();
        db.save_person_card(
            "host",
            "Cafe",
            &json!({
                "first_mes": "{{ CHAR }} welcomes {{user}}.",
                "alternate_greetings":[" ", "<bot> waves to <USER>", "{{description}}{{newline}}{{persona}} {{mesExamples}}"],
                "description":"With {{char}}", "mes_example":"{{User}}!"
            }),
            &json!({}),
        )
        .unwrap();
        for id in ["yuna", "minji"] {
            let mut member = db.person(id).unwrap().unwrap();
            member.kind = "cast".into();
            member.meta = json!({"host":"host","enabled":false});
            db.upsert_person(&member).unwrap();
        }
        let mut me = db.person("me").unwrap().unwrap();
        me.card = json!({"description":"I am {{user}}"});
        db.upsert_person(&me).unwrap();
        let info = crate::commands::create_story_for_store(&mut db, "Cafe".into(), "me".into(), vec!["host".into()], None, None).unwrap();
        let id = &info.id;
        assert_eq!(db.get_presence(id).unwrap(), info.people);
        let events = db.view(id, &["me", "host", "yuna", "minji"]).unwrap();
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!((event.seq, event.actor.as_deref(), event.channel.as_str()), (1, Some("host"), "scene"));
        assert_eq!(event.body, "Cafe welcomes Me.");
        assert_eq!(event.meta["candidates"].as_array().unwrap().len(), 3);
        db.choose_candidate(id, 1, 1).unwrap();
        assert_eq!(db.line(id).unwrap()[0].body, "Cafe waves to Me");
        db.choose_candidate(id, 1, 2).unwrap();
        let request = GenerateRequest::scene(&db, &info, "preview".into()).unwrap();
        assert_eq!(assemble_request(&db, &request).unwrap().messages[1].content, "With Cafe\nI am Me Me!");
        assert_eq!(db.line(id).unwrap().len(), 1);
        assert!(db.list_task_history(10).unwrap().is_empty());
    }

    #[tokio::test]
    async fn one_host_reply_uses_only_the_selected_cast_and_their_shared_history() {
        let mut store = store();
        store.add_person("host", "character", "Bookstore").unwrap();
        for id in ["yuna", "minji"] {
            let mut member = store.person(id).unwrap().unwrap();
            member.kind = "cast".into();
            member.meta = json!({"host":"host"});
            store.upsert_person(&member).unwrap();
        }
        let info = crate::commands::create_story_for_store(&mut store, "Gift".into(), "me".into(), vec!["host".into()], None, None).unwrap();
        assert_eq!(info.people.len(), 3);
        let story = &info.id;
        let at = "2026-12-01T12:00:00Z";
        store.set_presence(story, &["yuna".into()], at).unwrap();
        let request = GenerateRequest::scene(&store, &info, "gift".into()).unwrap();
        store
            .append_user_message(story, "me", &request.speakers, "Help me choose Minji's gift", at)
            .unwrap();
        let preview = assemble_request(&store, &request).unwrap();
        let system = &preview.messages[0].content;
        assert!(system.contains("Bookstore") && system.contains("Yuna card"));
        assert!(!system.contains("Minji card"));
        assert_eq!(preview.messages.len(), 2);
        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let provider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::text("red scarf")])));
        let (http, profile) = profile("http://fake", "openai", "gpt-test");
        let (handle, sent) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &profile,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();
        assert_eq!(serde_json::to_value(sent).unwrap(), serde_json::to_value(preview).unwrap());
        let task = handle.wait().await.unwrap();
        assert_eq!(provider.call_count(), 1);
        let mut db = db.lock().unwrap();
        db.set_presence(story, &info.people, at).unwrap();
        let seq = save_completion(&mut db, &request, &task, at).unwrap().unwrap();
        let events = db.view(story, &["me", "host", "yuna"]).unwrap();
        let reply = events.iter().find(|e| e.seq == seq).unwrap();
        assert_eq!(reply.actor.as_deref(), Some("host"));
        assert_eq!(reply.body, "red scarf");
        assert!(db.view(story, &["minji"]).unwrap().iter().all(|e| e.kind != "message"));
        db.set_plugin_enabled("memory", true).unwrap();
        let next = GenerateRequest::scene(&db, &info, "next".into()).unwrap();
        let shared = assemble_request(&db, &next).unwrap();
        assert_eq!(shared.messages.len(), 1);
        assert!(shared.messages[0].content.contains("Minji card"));
        assert!(!shared.messages[0].content.contains("red scarf"));
        assert!(!shared.messages[0].content.contains("gift"));
    }

    #[test]
    fn image_events_are_removed_before_the_recent_window_and_prompt() {
        let mut db = store();
        for index in 0..30 {
            db.append(
                "s",
                story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", &format!("line {index}"), &["me", "yuna", "minji"]),
            )
            .unwrap();
        }
        let mut image = story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "image", "private file path", &["me", "yuna", "minji"]);
        image.meta = json!({"path":"images/s/secret.png","mime":"image/png"});
        db.append("s", image).unwrap();

        let request = req("image-window", "yuna");
        let (_, events) = view(&db, &request).unwrap();
        assert_eq!(events.len(), 30);
        assert!(events.iter().all(|event| event.kind != "image"));
        let prompt = assemble_request(&db, &request).unwrap();
        assert!(!format!("{:?}", prompt).contains("secret.png"));
        assert!(format!("{:?}", prompt).contains("line 0"));
    }

    #[test]
    fn bookmarks_never_enter_character_views_or_prompts() {
        let mut db = store();
        let seq = db
            .append(
                "s",
                story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "shared line", &["me", "yuna"]),
            )
            .unwrap();
        let before = assemble_request(&db, &req("before", "yuna")).unwrap();
        db.add_bookmark("s", seq, Some("for me only")).unwrap();
        let after = assemble_request(&db, &req("after", "yuna")).unwrap();
        assert_eq!(serde_json::to_value(before).unwrap(), serde_json::to_value(after).unwrap());
        assert_eq!(db.view("s", &["me", "yuna"]).unwrap().len(), 1);
        assert_eq!(db.list_bookmarks("s").unwrap()[0].note.as_deref(), Some("for me only"));
    }

    #[test]
    fn lore_keyword_and_regex_are_applied() {
        let entry = LoreEntry {
            comment: String::new(),
            category: String::new(),
            keys: vec!["blue key".into()],
            secondary_keys: vec![],
            content: "LORE".into(),
            enabled: true,
            priority: 1,
            constant: false,
            raw: json!({}),
        };
        assert!(lore_matches(&entry, "the BLUE KEY is here"));
        assert!(!lore_matches(&entry, "nothing"));
        let script = tavern::RegexScript {
            name: "replace".into(),
            find_regex: "/LORE/".into(),
            replace_string: "FACT".into(),
            trim_strings: vec![],
            placement: vec![tavern::RegexPlacement::WorldInfo],
            target: tavern::RegexTarget::Prompt,
            scope: tavern::Scope::Preset,
            substitute_macros: tavern::MacroMode::None,
            run_on_edit: true,
            min_depth: None,
            max_depth: None,
            enabled: true,
            sort_order: 0,
            raw: json!({}),
        };
        let mut preset = tavern::parse_preset(br#"{"prompts":[]}"#, "test").unwrap();
        preset.regex.push(script);
        let text = Processor::new(&[], Some(&preset), "s", &[], "", "").lore("LORE entry");
        assert_eq!(text, "FACT entry");
    }

    #[test]
    fn triggered_lore_is_in_the_assembled_prompt_and_registry_can_override() {
        let entry = LoreEntry {
            comment: String::new(),
            category: String::new(),
            keys: vec!["blue key".into()],
            secondary_keys: vec![],
            content: "Room is upstairs".into(),
            enabled: true,
            priority: 1,
            constant: false,
            raw: json!({}),
        };
        let book = tavern::Lorebook {
            name: "book".into(),
            description: None,
            entries: vec![entry],
            warnings: vec![],
            raw: json!({}),
        };
        let events = vec![Event {
            story: "s".into(),
            seq: 1,
            at: "2026-12-01T12:00:00Z".into(),
            real_at: "2026-12-01T12:00:00Z".into(),
            channel: "scene".into(),
            kind: "message".into(),
            actor: Some("me".into()),
            actor_name: None,
            place: None,
            body: "I found the blue key".into(),
            meta: json!({}),
            deleted: false,
            uid: "u-1".into(),
            rev: 1,
        }];
        let custom = crate::service::prompts::PromptRegistry::with_overrides(std::collections::HashMap::from([(
            "channel.scene".to_string(),
            "Custom scene instruction".to_string(),
        )]));
        let (prompt, _) = assemble(
            AssemblyInput {
                preset: None,
                lorebooks: &[book],
                people: &[],
                events: &events,
                speakers: &[],
                persona: "me",
                channel: "scene",
                zone1_history: "",
                memory: "",
                phone_enabled: false,
                memory_enabled: false,
                generation: "normal",
            },
            &custom,
            &Processor::default(),
            None,
        );
        let system = &prompt.messages[0].content;
        assert!(system.contains("Custom scene instruction"));
        assert!(!system.contains("Continue the scene naturally."));
        assert!(!system.contains("Room is upstairs"), "키워드 로어는 Zone 1 시스템 프리픽스를 오염시키지 않는다");
        let full = prompt.messages.iter().map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        assert!(full.contains("Room is upstairs"), "키워드 로어는 Zone 2에 주입된다");
    }

    #[test]
    fn zone2_keeps_zone1_prefix_identical_across_turns_and_adapters() {
        let mut db = store();
        db.set_plugin_enabled("memory", true).unwrap();
        let raw = json!({
            "entries": [
                {"keys": [], "constant": true, "content": "CONST_WORLD_RULE"},
                {"keys": ["lantern"], "constant": false, "content": "DYNAMIC_LANTERN_LORE"}
            ]
        });
        let book = tavern::parse_lorebook(raw.to_string().as_bytes(), "b1").unwrap();
        db.save_library_item(&LibraryItem {
            id: "b1".into(),
            name: "b1".into(),
            kind: "lorebook".into(),
            data: json!(book),
            raw: json!({}),
            created_at: "2026-12-01T12:00:00Z".into(),
        })
        .unwrap();
        db.update_story_settings("s", serde_json::from_value(json!({"lorebooks":["b1"]})).unwrap())
            .unwrap();

        // Day 1 history + Yuna's diary ONLY (persona 'me' has NO diary — tests 1:1 diary fix!)
        db.append_user_message("s", "me", &["yuna".into()], "first greeting", "2026-12-01T10:00:00Z")
            .unwrap();
        db.append(
            "s",
            story::NewEvent::new("2026-12-01T10:01:00Z", "scene", "message", "hello there", &["me", "yuna"]).actor("yuna"),
        )
        .unwrap();
        let (key, _) = db.diary_source("s", "yuna", "2026-12-01").unwrap();
        db.save_diary("s", "yuna", "2026-12-01", &key, "Yuna remembered day 1 clearly.").unwrap();

        // Turn 2 (next day on Real clock): normal input (no keyword lore)
        db.append_user_message("s", "me", &["yuna".into()], "how are you today?", "2026-12-02T10:01:00Z")
            .unwrap();
        let p2 = assemble_request(&db, &req("t2", "yuna")).unwrap();
        let p2_text = serde_json::to_string(&p2).unwrap();
        assert!(p2.messages[0].content.contains("CONST_WORLD_RULE"));
        assert!(!p2.messages[0].content.contains("Yuna remembered day 1 clearly."));
        assert!(
            p2_text.contains("Yuna remembered day 1 clearly."),
            "1:1 화자 일기는 페르소나 일기 없이도 주입된다"
        );
        assert!(!p2_text.contains("Recent:"), "원문 대화 기록을 Recent로 중복 주입하지 않는다");

        // Turn 3: assistant reply + user triggers keyword lore ('lantern')
        db.append(
            "s",
            story::NewEvent::new("2026-12-02T10:02:00Z", "scene", "message", "doing great", &["me", "yuna"]).actor("yuna"),
        )
        .unwrap();
        db.append_user_message("s", "me", &["yuna".into()], "bring the lantern", "2026-12-02T10:03:00Z")
            .unwrap();
        let p3 = assemble_request(&db, &req("t3", "yuna")).unwrap();
        // Zone 1 leading system message is BYTE-IDENTICAL across turns!
        assert_eq!(p2.messages[0].content, p3.messages[0].content);
        assert!(!p3.messages[0].content.contains("DYNAMIC_LANTERN_LORE"));
        assert!(serde_json::to_string(&p3).unwrap().contains("DYNAMIC_LANTERN_LORE"));

        // Verify Claude & Gemini adapters keep system prompt identical across turns!
        let c2 = crate::adapter::claude_adapter::ClaudeClient::body("claude-test", &p2);
        let c3 = crate::adapter::claude_adapter::ClaudeClient::body("claude-test", &p3);
        assert_eq!(c2["system"], c3["system"], "Claude system cache prefix must stay identical");

        let g2 = crate::adapter::gemini_adapter::gemini_body(&p2);
        let g3 = crate::adapter::gemini_adapter::gemini_body(&p3);
        assert_eq!(g2["systemInstruction"], g3["systemInstruction"], "Gemini systemInstruction must stay identical");
    }

    #[test]
    fn prompt_overrides_load_from_storage_and_reset_to_registry_defaults() {
        let mut db = store();
        db.set_prompt_override("channel.scene", "Stored scene override").unwrap();
        let prompt = assemble_request(&db, &req("stored-prompt", "yuna")).unwrap();
        assert!(prompt.messages[0].content.contains("Stored scene override"));
        assert!(!prompt.messages[0].content.contains("Continue the scene naturally."));
        db.reset_prompt_override("channel.scene").unwrap();
        let prompt = assemble_request(&db, &req("reset-prompt", "yuna")).unwrap();
        assert!(prompt.messages[0].content.contains("Continue the scene naturally."));
        assert!(crate::service::prompts::PromptRegistry::default().get("missing.key").is_none());
    }

    #[tokio::test]
    async fn speaker_view_is_filtered_and_preview_is_the_provider_prompt_once() {
        let mut store = store();
        store
            .append(
                "s",
                story::NewEvent::new("2026-12-01T12:00:00Z", "dm:yuna", "message", "Yuna secret", &["me", "yuna"]),
            )
            .unwrap();
        store
            .append(
                "s",
                story::NewEvent::new("2026-12-01T12:00:00Z", "dm:minji", "message", "Minji heard", &["me", "minji"]),
            )
            .unwrap();
        let db = Arc::new(Mutex::new(store));
        let mut request = req("one", "minji");
        request.channel = "dm:minji".into();
        let preview = assemble_request(&db.lock().unwrap(), &request).unwrap();
        assert!(!format!("{:?}", preview).contains("Yuna secret"));
        assert!(format!("{:?}", preview).contains("Minji heard"));

        let provider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::text("reply")])));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let (http, profile) = profile("http://fake", "openai", "gpt-test");
        let (handle, sent) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &profile,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();
        let (duplicate, duplicate_prompt) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &profile,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();
        assert_eq!(duplicate_prompt.messages[0].content, sent.messages[0].content);
        let task = handle.wait().await.unwrap();
        assert_eq!(duplicate.wait().await.unwrap(), task);
        assert_eq!(task.state, story::TaskState::Completed);
        assert_eq!(provider.call_count(), 1);
        assert_eq!(
            provider.calls()[0].prompt.messages.iter().map(|m| &m.content).collect::<Vec<_>>(),
            sent.messages.iter().map(|m| &m.content).collect::<Vec<_>>()
        );
        let seq = save_completion(&mut db.lock().unwrap(), &request, &task, "2026-12-01T12:00:00Z")
            .unwrap()
            .unwrap();
        let saved = db
            .lock()
            .unwrap()
            .view("s", &["me", "minji"])
            .unwrap()
            .into_iter()
            .find(|e| e.seq == seq)
            .unwrap();
        assert_eq!(saved.actor.as_deref(), Some("minji"));
        assert_eq!(saved.body, "reply");
    }

    #[tokio::test]
    async fn variants_use_one_call_each_and_keep_lint_with_the_selected_body() {
        let mut store = store();
        store.set_app_setting(&json!({"lint":{"enabled":true,"normalizeEllipsis":true}})).unwrap();
        let db = Arc::new(Mutex::new(store));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let provider = Box::leak(Box::new(ScriptedProvider::new(
            ["old...", "new...", "other...", " again"].map(ScriptedReply::text),
        )));
        let (http, profile) = profile("http://fake", "openai", "gpt-test");
        for (n, (action, expected, count)) in [
            (None, "old…", 1),
            (Some(Variant::Regenerate), "new…", 1),
            (Some(Variant::Swipe), "other…", 2),
            (Some(Variant::Continue), "other… again", 3),
        ]
        .into_iter()
        .enumerate()
        {
            let mut request = req(&format!("variant{n}"), "yuna");
            request.variant = action.map(|v| (1, v));
            let (handle, prompt) = generate(
                GenerateContext {
                    db: db.clone(),
                    tasks: &tasks,
                    provider,
                    http: &http,
                    profile: &profile,
                    credential: "",
                    on_delta: Box::new(|_| {}),
                },
                &request,
            )
            .unwrap();
            assert_eq!(prompt.messages.len(), if action == Some(Variant::Continue) { 2 } else { 1 });
            let task = handle.wait().await.unwrap();
            assert_eq!(provider.call_count(), n + 1);
            let mut store = db.lock().unwrap();
            assert_eq!(save_completion(&mut store, &request, &task, "2026-12-01T12:00:00Z").unwrap(), Some(1));
            let events = store.line("s").unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].body, expected);
            let meta = &events[0].meta;
            assert_eq!(meta["candidates"].as_array().unwrap().len(), count);
            if n < 3 {
                assert_eq!(meta["lint"]["original"], task.draft);
                assert_eq!(meta["lint"]["findings"][0]["fixed"], true);
            }
            if n > 0 {
                assert_eq!(meta["edits"], json!(["old…"]));
                assert!(!meta["candidates"].as_array().unwrap().contains(&json!("old…")));
            }
        }
        let mut store = db.lock().unwrap();
        for (index, body) in [(0, "new…"), (1, "other…")] {
            store.choose_candidate("s", 1, index).unwrap();
            let row = &store.line("s").unwrap()[0];
            assert_eq!(row.body, body);
            assert_eq!(row.meta["lint"]["content"], body);
        }
        assert_eq!(provider.call_count(), 4);
    }

    #[test]
    fn replacing_an_answer_does_not_send_it_back_via_memory_or_recall() {
        let mut db = store();
        let at = "2026-12-01T12:00:00Z";
        db.set_plugin_enabled("memory", true).unwrap();
        db.append_user_message("s", "me", &["yuna".into()], "scarf question", at).unwrap();
        let seq = db
            .append(
                "s",
                story::NewEvent::new(at, "scene", "message", "scarf spoiler", &["me", "yuna"]).actor("yuna"),
            )
            .unwrap();
        for person in ["me", "yuna"] {
            let key = db.diary_source("s", person, "2026-12-01").unwrap().0;
            db.save_diary("s", person, "2026-12-01", &key, "diary spoiler").unwrap();
            db.pin_diary("s", person, "2026-12-01", true).unwrap();
            db.add_memory_pin("s", person, "event", &seq.to_string(), "spoiler").unwrap();
        }
        for variant in [Variant::Regenerate, Variant::Swipe, Variant::Continue] {
            let mut request = req("preview", "yuna");
            request.variant = Some((seq, variant));
            let prompt = assemble_request(&db, &request).unwrap();
            let text = serde_json::to_string(&prompt).unwrap();
            assert!(text.contains("scarf question"));
            assert_eq!(text.contains("spoiler"), variant == Variant::Continue);
        }
    }

    #[test]
    fn hide_and_delete_exclude_messages_from_preview_and_memory() {
        let mut db = store();
        db.set_plugin_enabled("memory", true).unwrap();
        let seq = db.append_user_message("s", "me", &["yuna".into()], "secret", "2026-12-01T12:00:00Z").unwrap();
        let preview = |db: &Store| serde_json::to_string(&assemble_request(db, &req("preview", "yuna")).unwrap()).unwrap();
        assert!(preview(&db).contains("secret"));
        db.set_message_hidden("s", seq, true).unwrap();
        assert!(!preview(&db).contains("secret"));
        db.set_message_hidden("s", seq, false).unwrap();
        assert!(preview(&db).contains("secret"));
        db.delete("s", seq).unwrap();
        assert!(!preview(&db).contains("secret"));
    }

    #[test]
    fn only_the_latest_ai_event_can_be_regenerated() {
        let mut db = store();
        db.append(
            "s",
            story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "first", &["me", "yuna"]).actor("yuna"),
        )
        .unwrap();
        db.append(
            "s",
            story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "later", &["me", "minji"]).actor("minji"),
        )
        .unwrap();
        assert!(latest_ai_event(&db, "s", "me", 1).is_err());
        assert_eq!(latest_ai_event(&db, "s", "me", 2).unwrap().body, "later");
    }

    #[test]
    fn plugin_tag_instructions_follow_enabled_plugins() {
        let registry = crate::service::prompts::PromptRegistry::default();
        let input = |phone_enabled, memory_enabled| AssemblyInput {
            preset: None,
            lorebooks: &[],
            people: &[],
            events: &[],
            speakers: &[],
            persona: "me",
            channel: "scene",
            zone1_history: "",
            memory: "",
            phone_enabled,
            memory_enabled,
            generation: "normal",
        };
        let off = assemble(input(false, false), &registry, &Processor::default(), None).0.messages[0]
            .content
            .clone();
        assert!(!off.contains("<sms"));
        assert!(!off.contains("<open"));
        let on = assemble(input(true, true), &registry, &Processor::default(), None).0.messages[0]
            .content
            .clone();
        assert!(on.contains("<sms"));
        assert!(on.contains("<open"));
    }

    #[tokio::test]
    async fn failed_call_leaves_no_generated_event() {
        let mut db = store();
        let request = req("failure", "minji");
        let provider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::error(
            crate::error::ErrorCode::AiProviderTimeout,
            "timeout",
            true,
        )])));
        let db_for_tasks = Arc::new(Mutex::new(store()));
        let tasks = TaskManager::new(db_for_tasks.clone()).unwrap();
        let (http, profile) = profile("http://fake", "openai", "gpt-test");
        let (handle, _) = generate(
            GenerateContext {
                db: db_for_tasks.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &profile,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();
        let task = handle.wait().await.unwrap();
        assert_eq!(task.state, story::TaskState::Failed);
        assert_eq!(save_completion(&mut db, &request, &task, "2026-12-01T12:00:00Z").unwrap(), None);
        assert!(db.line("s").unwrap().is_empty());
    }

    #[test]
    fn d1_d2_zone1_has_no_relative_time_and_prefix_bytes_stay_identical_across_10_turns_of_changing_zone2() {
        let mut db = store();
        db.set_plugin_enabled("memory", true).unwrap();
        // Add an episode on Dec 1 and an older event so recall triggers "days ago" in Zone 2 ONLY.
        let s1 = db
            .append(
                "s",
                story::NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Bookstore lantern promise", &["me", "yuna"]).actor("me"),
            )
            .unwrap();
        db.record_episode(
            "s",
            s1,
            s1,
            "2026-12-01",
            "Bookstore",
            "User and Yuna met at the bookstore.",
            &[],
            &["me", "yuna"],
            "ep1",
            false,
        )
        .unwrap();

        // Advance story clock by 14 days so Zone 2 recall computes "14 days ago".
        let mut later = story::NewEvent::new("2026-12-15T12:00:00Z", "scene", "message", "Remember the bookstore lantern?", &["me", "yuna"]).actor("me");
        later.at = Some("2026-12-15T12:00:00Z");
        db.append("s", later).unwrap();

        // Simulate 10 consecutive turns where Zone 2 (short-term note) changes every single turn:
        // Zone 1 system prefix bytes MUST remain 100% identical across all 10 turns AND contain ZERO "days ago"!
        let mut baseline_zone1: Option<String> = None;
        for turn in 1..=10 {
            db.upsert_short_term_note(
                "s",
                "intent",
                "dynamic_intent",
                &format!("Dynamic Zone 2 intent for turn {turn}"),
                "active",
                Some(s1),
                None,
                false,
            )
            .unwrap();
            let prompt = assemble_request(&db, &req(&format!("t-{turn}"), "yuna")).unwrap();
            // Zone 1 = leading system message(s) before chat history; Zone 2 = tail dynamic injection.
            let zone1 = prompt.messages[0].content.clone();
            assert!(!zone1.contains("days ago"), "Zone 1 MUST NOT contain relative time 'days ago': {zone1}");
            assert!(!zone1.contains(&format!("Dynamic Zone 2 intent for turn {turn}")), "Zone 2 leaked into Zone 1");
            if let Some(ref base) = baseline_zone1 {
                assert_eq!(&zone1, base, "Zone 1 prefix bytes drifted on turn {turn}");
            } else {
                baseline_zone1 = Some(zone1);
            }
            // Confirm Zone 2 actually received the turn's changing dynamic memory.
            let full_json = serde_json::to_string(&prompt.messages[1..]).unwrap();
            assert!(full_json.contains(&format!("Dynamic Zone 2 intent for turn {turn}")));
        }
    }

    #[tokio::test]
    async fn e3_f4_duplicate_request_id_reuses_inflight_task_and_db_mutex_is_unlocked_during_http_stream() {
        use tokio::sync::Notify;

        struct BlockingStreamProvider {
            started: Arc<Notify>,
            release: Arc<Notify>,
            calls: std::sync::atomic::AtomicUsize,
        }

        #[async_trait::async_trait]
        impl crate::adapter::AiProvider for BlockingStreamProvider {
            async fn generate(
                &self,
                _call: &crate::adapter::ProviderCall<'_>,
                _prompt: &PromptMessage,
                _on_delta: &mut crate::adapter::OnDelta<'_>,
            ) -> Result<crate::adapter::Generation, crate::error::AppError> {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.started.notify_one();
                self.release.notified().await;
                Ok(crate::adapter::Generation {
                    content: "streamed reply".into(),
                    usage: Some((10, 10)),
                    cached_tokens: None,
                    cache_write_tokens: None,
                    input_excludes_cache: false,
                    finish_reason: Some("stop".into()),
                })
            }

            async fn list_models(&self, _call: &crate::adapter::ProviderCall<'_>) -> Result<Vec<String>, crate::error::AppError> {
                unreachable!()
            }
        }

        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let provider: &'static BlockingStreamProvider = Box::leak(Box::new(BlockingStreamProvider {
            started: started.clone(),
            release: release.clone(),
            calls: std::sync::atomic::AtomicUsize::new(0),
        }));

        let db = Arc::new(Mutex::new(store()));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let (http, prof) = profile("http://fake", "openai", "gpt-test");
        let request = req("same-req-1", "yuna");

        let (h1, _) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();

        started.notified().await;

        // F4: While HTTP stream is actively in flight, `Mutex<Store>` MUST NOT be held!
        assert!(db.try_lock().is_ok(), "Mutex<Store> must NOT be held during HTTP streaming!");

        // E3: Duplicate submission with the same request_id reattaches instead of firing a 2nd paid call!
        let (h2, _) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &request,
        )
        .unwrap();

        release.notify_one();
        let (t1, t2) = tokio::join!(h1.wait(), h2.wait());
        assert_eq!(t1.unwrap().draft, "streamed reply");
        assert_eq!(t2.unwrap().draft, "streamed reply");
        assert_eq!(
            provider.calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "duplicate request_id must make exact 1 AI call"
        );
    }

    #[test]
    fn d5_four_buckets_are_strictly_disjoint_and_never_exceed_available_limit() {
        let prior_msgs = vec![50u32; 20];
        let plan = plan_four_buckets(8192, 1024, 600, 100, 200, 150, &prior_msgs).unwrap();
        assert_eq!(plan.available, 7168);
        assert_eq!(plan.mandatory, 700);
        assert_eq!(plan.recent_raw_kept, 10);
        assert_eq!(plan.bucket1_priority, 850);
        let after_b1 = plan.available - plan.mandatory - plan.bucket1_priority;
        assert_eq!(plan.bucket2_dynamic_cap, ((after_b1 * 20) / 100).min(2500));
        assert_eq!(plan.bucket3_history_cap, ((after_b1 * 25) / 100).min(4000));
        assert!(plan.bucket4_older_cap >= (after_b1 * 55) / 100);
        assert_eq!(
            plan.mandatory + plan.bucket1_priority + plan.bucket2_dynamic_cap + plan.bucket3_history_cap + plan.bucket4_older_cap,
            plan.available
        );

        let tight = plan_four_buckets(1000, 200, 500, 100, 150, 30, &prior_msgs).unwrap();
        assert!(tight.recent_raw_kept < 10);
        assert!(tight.mandatory + tight.bucket1_priority + tight.bucket2_dynamic_cap + tight.bucket3_history_cap + tight.bucket4_older_cap <= tight.available);
    }

    #[tokio::test]
    async fn s7c_d4_mandatory_overflow_blocks_api_call_with_zero_provider_calls() {
        let mut s = store();
        let raw_preset = json!({
            "prompts": [{"identifier": "main", "content": "main"}, {"identifier": "chatHistory", "marker": true}],
            "openai_max_context": 256,
            "openai_max_tokens": 128
        });
        let parsed = tavern::parse_preset(raw_preset.to_string().as_bytes(), "Tiny").unwrap();
        s.save_library_item(&LibraryItem {
            id: "preset-tiny".into(),
            kind: "preset".into(),
            name: "Tiny".into(),
            data: json!(parsed),
            raw: raw_preset,
            created_at: "2026-12-01T12:00:00Z".into(),
        })
        .unwrap();
        s.update_story_settings(
            "s",
            story::StorySettingsPatch {
                preset: Some("preset-tiny".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let huge_input = "word ".repeat(350);
        s.append_user_message("s", "me", &["yuna".into()], &huge_input, "2026-12-01T12:00:00Z").unwrap();

        let db = Arc::new(Mutex::new(s));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::text("must not run")])));
        let (http, prof) = profile("http://fake", "openai", "gpt-test");

        let err = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &req("s7c-overflow", "yuna"),
        )
        .err()
        .expect("expected ContextLimitExceeded");
        assert!(
            matches!(err, story::Error::ContextLimitExceeded { .. }),
            "expected ContextLimitExceeded, got {err:?}"
        );
        assert_eq!(provider.call_count(), 0, "S7-C: over-limit mandatory prompt MUST make 0 provider API calls");
    }

    #[tokio::test]
    async fn s11a_s11b_zone1_history_stays_byte_identical_across_date_jump_and_zone2_churn() {
        let mut s = store();
        s.set_plugin_enabled("memory", true).unwrap();
        let s1 = s
            .append(
                "s",
                story::NewEvent::new("2026-12-01T10:00:00Z", "scene", "message", "Met at bookstore", &["me", "yuna"]).actor("me"),
            )
            .unwrap();
        s.record_episode(
            "s",
            s1,
            s1,
            "2026-12-01",
            "Bookstore",
            "User and Yuna met at the bookstore.",
            &[],
            &["me", "yuna"],
            "e1",
            false,
        )
        .unwrap();
        s.advance_cache_compression("s", s1).unwrap();

        let p_day1 = assemble_request(&s, &req("day1", "yuna")).unwrap();
        let z1_day1 = p_day1.messages[0].content.clone();
        assert!(
            z1_day1.contains("[2026-12-01 · Episode] Bookstore"),
            "Zone 1 should include absolute-dated frozen history"
        );
        assert!(!z1_day1.contains("days ago"), "S11-A: Zone 1 must never include relative time");

        s.set_clock_driver("s", story::ClockDriver::Manual, "2026-12-01T10:00:00Z").unwrap();
        s.next_day("s", "2026-12-15T10:00:00Z", &["me", "yuna"]).unwrap();
        s.upsert_short_term_note("s", "goal", "g1", "Zone 2 changed dynamically", "active", Some(s1), None, false)
            .unwrap();
        let p_day15 = assemble_request(&s, &req("day15", "yuna")).unwrap();
        let z1_day15 = p_day15.messages[0].content.clone();
        assert_eq!(
            z1_day1, z1_day15,
            "S11-A & S11-B: Zone 1 bytes must remain 100% identical across date jump and Zone 2 churn"
        );

        let db = Arc::new(Mutex::new(s));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([ScriptedReply::text("cached reply")])));
        let (http, prof) = profile("http://fake", "openai", "gpt-4.1");
        let (handle, _) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &req("diag-1", "yuna"),
        )
        .unwrap();
        handle.wait().await.unwrap();

        let guard = db.lock().unwrap();
        let usage = context_usage(&guard, &req("diag-check", "yuna")).unwrap();
        let cache = usage.cache.unwrap();
        assert_eq!(cache.epoch, 2);
        assert!(!cache.prefix_hash.is_empty());
        assert_eq!(cache.recent.len(), 1);
    }

    #[tokio::test]
    async fn e4_turn_call_cap_blocks_second_main_call_on_same_turn() {
        let mut s = store();
        s.append_user_message("s", "me", &["yuna".into()], "hello", "2026-12-01T12:00:00Z").unwrap();
        let db = Arc::new(Mutex::new(s));
        let tasks = TaskManager::new(db.clone()).unwrap();
        let provider: &'static ScriptedProvider = Box::leak(Box::new(ScriptedProvider::new([
            ScriptedReply::text("reply 1"),
            ScriptedReply::text("reply 2"),
        ])));
        let (http, prof) = profile("http://fake", "openai", "gpt-test");

        let (h1, _) = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &req("turn-req-1", "yuna"),
        )
        .unwrap();
        h1.wait().await.unwrap();

        let err = generate(
            GenerateContext {
                db: db.clone(),
                tasks: &tasks,
                provider,
                http: &http,
                profile: &prof,
                credential: "",
                on_delta: Box::new(|_| {}),
            },
            &req("turn-req-2", "yuna"),
        )
        .err()
        .expect("expected TurnCallLimitExceeded");
        assert!(
            matches!(err, story::Error::TurnCallLimitExceeded { .. }),
            "expected TurnCallLimitExceeded, got {err:?}"
        );
        assert_eq!(provider.call_count(), 1, "E4: second main call on same turn must not reach provider");
    }
}
