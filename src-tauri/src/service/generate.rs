use std::collections::BTreeSet;

use crate::service::regex_scripts::{self, Processor, RegexPlacement};
use serde_json::Value;
use story::{Event, LibraryItem, Person, Store};
use tavern::{LoreEntry, Preset};

mod context;
pub use context::ContextUsage;
use context::SystemParts;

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
    let prompt = {
        let store = ctx.db.lock().map_err(|_| story::Error::LockPoisoned)?;
        assemble_request(&store, request)?
    };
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
    Ok((handle, prompt))
}

pub fn assemble_request(store: &Store, request: &GenerateRequest) -> story::Result<PromptMessage> {
    Ok(assemble_scene(store, request)?.0)
}

pub fn context_usage(store: &Store, request: &GenerateRequest) -> story::Result<ContextUsage> {
    Ok(assemble_scene(store, request)?.1)
}

fn assemble_scene(store: &Store, request: &GenerateRequest) -> story::Result<(PromptMessage, ContextUsage)> {
    let data = resources(store, request)?;
    let memory = if data.memory_enabled {
        let refs = data.viewers.iter().map(String::as_str).collect::<Vec<_>>();
        let query = data.events.last().map_or("", |event| event.body.as_str());
        let through = request
            .variant
            .map_or(i64::MAX, |(seq, action)| if action == Variant::Continue { seq } else { seq.saturating_sub(1) });
        store.memory_block_through(&request.story, &refs, query, 600, through)?.text
    } else {
        memory_slot(&EmptyMemory, &data.viewers, &data.events)
    };
    let registry = crate::service::prompts::PromptRegistry::from_store(store)?;
    let (prompt, parts) = assemble(
        AssemblyInput {
            preset: data.preset.as_ref(),
            lorebooks: &data.lorebooks,
            people: &data.people,
            events: &data.events,
            speakers: &request.speakers,
            persona: &request.viewer_persona,
            channel: &request.channel,
            memory: &memory,
            phone_enabled: data.phone_enabled,
            memory_enabled: data.memory_enabled,
        },
        &registry,
        &data.scripts,
        data.note.as_ref(),
    );
    let usage = ContextUsage::from_prompt(&prompt, parts, &data);
    Ok((prompt, usage))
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
        let query = data.events.last().map_or("", |event| event.body.as_str());
        store.memory_block(&request.story, &refs, query, 600)?.used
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
    for (tag, audience) in tags.iter().zip(&tag_refs) {
        bundle.push(story::NewEvent::new(at, &tag.channel, &tag.kind, &tag.body, audience));
    }
    Ok(store.append_bundle(&request.story, bundle)?.first().copied())
}

const RECENT_WINDOW: usize = 30;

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
    pub memory: &'a str,
    pub phone_enabled: bool,
    pub memory_enabled: bool,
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
    if events.len() > RECENT_WINDOW {
        events.drain(..events.len() - RECENT_WINDOW);
    }
    Ok((viewers, events))
}

pub fn edit_scene_message(store: &mut Store, story: &str, seq: i64, content: &str) -> story::Result<()> {
    let info = store.story_info(story)?.ok_or(story::Error::MissingStory)?;
    let mut request = GenerateRequest::scene(store, &info, String::new())?;
    let event = store
        .story_events(story, &request.viewer_persona)?
        .into_iter()
        .find(|e| e.story == story && e.seq == seq && e.kind == "message")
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
        .map(|event| (event.story.clone(), event.seq));
    match (
        latest,
        line.into_iter().find(|event| event.story == story_id && event.seq == seq && !event.deleted),
    ) {
        (Some((story, latest_seq)), Some(target)) if (story.as_str(), latest_seq) == (story_id, seq) => Ok(target),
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
    let persona_card = persona.map(|p| format!("{}\n{}", p.name, card_text(&p.card)));
    let speaker_cards = input
        .speakers
        .iter()
        .filter_map(|id| input.people.iter().find(|p| p.id == *id))
        .map(|p| format!("{}\n{}", p.name, card_text(&p.card)))
        .collect::<Vec<_>>();
    let recent_text = input.events.iter().map(|e| e.body.as_str()).collect::<Vec<_>>().join("\n");
    let mut entries: Vec<&LoreEntry> = input
        .lorebooks
        .iter()
        .flat_map(|book| book.entries.iter())
        .filter(|e| lore_matches(e, &recent_text))
        .collect();
    entries.sort_by_key(|e| e.priority);
    let lore = entries.into_iter().map(|e| scripts.lore(&e.content)).collect::<Vec<_>>().join("\n\n");
    let lore_tokens = context::tokens(&lore);
    let (mut persona_marker, mut speaker_marker, mut lore_marker) = (false, false, false);
    if let Some(preset) = input.preset {
        for block in &preset.blocks {
            if !block.enabled {
                continue;
            }
            match block.identifier.as_str() {
                "personaDescription" => {
                    persona_marker = true;
                    if let Some(card) = &persona_card {
                        parts.push(card.clone());
                    }
                }
                "charDescription" | "charPersonality" | "scenario" => {
                    speaker_marker = true;
                    parts.extend(speaker_cards.clone());
                }
                "worldInfo" => {
                    lore_marker = true;
                    if !lore.is_empty() {
                        counts.world_info += lore_tokens;
                        parts.push(lore.clone());
                    }
                }
                _ if !block.content.trim().is_empty() => parts.push(block.content.clone()),
                _ => {}
            }
        }
    }
    if !persona_marker {
        if let Some(card) = persona_card {
            parts.push(card);
        }
    }
    if !speaker_marker {
        parts.extend(speaker_cards);
    }
    if !lore_marker && !lore.is_empty() {
        counts.world_info += lore_tokens;
        parts.push(lore);
    }
    if !input.memory.trim().is_empty() {
        counts.plugins += context::tokens(input.memory);
        parts.push(input.memory.to_string());
    }
    let mut messages = vec![PromptMessageItem {
        role: PromptRole::System,
        content: parts.join("\n\n"),
        token: 0,
        images: vec![],
    }];
    for (i, event) in input.events.iter().enumerate() {
        let (role, placement) = if event.actor.as_ref().is_some_and(|a| input.speakers.contains(a)) {
            (PromptRole::Assistant, RegexPlacement::AiOutput)
        } else {
            (PromptRole::User, RegexPlacement::UserInput)
        };
        let content = scripts.history(&event.body, placement, input.events.len() - 1 - i);
        messages.push(PromptMessageItem {
            role,
            content,
            token: 0,
            images: vec![],
        });
    }
    if let (Some((text, depth)), Some(template)) = (note, registry.get("channel.author_note")) {
        // The current user input is already persisted, but isn't part of the preceding history.
        let current = usize::from(messages.last().is_some_and(|m| m.role == PromptRole::User));
        let index = (messages.len() - current).saturating_sub(*depth as usize).max(1);
        messages.insert(
            index,
            PromptMessageItem {
                role: PromptRole::System,
                content: template.replace("{{note}}", text),
                token: 0,
                images: vec![],
            },
        );
    }
    for message in &mut messages {
        message.token = i64::from(context::tokens(&message.content)) + 4;
    }
    (
        PromptMessage {
            chat_options: options(input.preset),
            messages,
        },
        counts,
    )
}

fn options(preset: Option<&Preset>) -> ChatOptions {
    let mut options = ChatOptions::default();
    if let Some(settings) = preset.map(|p| &p.settings) {
        options.temperature = settings["temperature"].as_f64().map(|n| n as f32);
        options.max_tokens = settings["max_tokens"].as_u64().and_then(|n| u32::try_from(n).ok()).or(options.max_tokens);
        options.top_p = settings["top_p"].as_f64().map(|n| n as f32);
        options.top_k = settings["top_k"].as_u64().and_then(|n| u32::try_from(n).ok());
        options.stream = settings["stream"].as_bool().unwrap_or(true);
    }
    options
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
    let mut people = store.list_people()?;
    let items: Vec<LibraryItem> = store.list_library(None)?;
    let info = store.story_info(&request.story)?.ok_or(story::Error::MissingStory)?;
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
    people.retain(|p| info.people.contains(&p.id) || viewers.contains(&p.id));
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
        assert_eq!(events.len(), RECENT_WINDOW);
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
            place: None,
            body: "I found the blue key".into(),
            meta: json!({}),
            deleted: false,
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
                memory: "",
                phone_enabled: false,
                memory_enabled: false,
            },
            &custom,
            &Processor::default(),
            None,
        );
        let system = &prompt.messages[0].content;
        assert!(system.contains("Room is upstairs"));
        assert!(system.contains("Custom scene instruction"));
        assert!(!system.contains("Continue the scene naturally."));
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
            memory: "",
            phone_enabled,
            memory_enabled,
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
}
