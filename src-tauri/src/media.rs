//! Translation, speech, and pictures. Each is off until the person turns it on, runs once per
//! request, and reserves its cost first like every other paid call.

use std::{future::Future, path::Path, sync::LazyLock, time::SystemTime};

use chrono::Utc;
use provider_core as p;
use sha2::{Digest, Sha256};
use story_core::{self as s, StoryCoreError::Domain};
use sync_core::blobs::Blob;
use tokio::sync::Semaphore;

use crate::{
    app_settings::{MediaChoiceV1, MemoryModelV1},
    ipc::{phase1_commands::provider_error, *},
    story_store::StoryStore,
};

pub const ILLUSTRATION: &str = "illustration";
const ILLUSTRATIONS: &str = "notice:illustrations";
const SPEECH_DIR: &str = "speech";
const MAX_SPEECH_CHARS: usize = 5_000;
const MAX_SPEECH_CACHE_BYTES: u64 = 200 * 1024 * 1024;
const MAX_TRANSLATIONS: i64 = 20_000;
const MAX_TEXTS: usize = 50;
/// Some models think before they write even a few words.
const MAX_SHORT_TOKENS: u32 = 2_048;
const DISABLED: s::StoryCoreError = Domain("FEATURE_DISABLED");
/// Providers limit parallel requests harder than the task engine does.
static CALLS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));

type Reply<T> = Result<(T, Option<p::Usage>), p::ProviderCallError>;

/// Who a paid call is made for, held to the moment it was asked.
#[derive(Clone, Default)]
pub(crate) struct Guard {
    fence: s::VisibilityFence,
    /// The story and the persona it was played with when asked.
    story: Option<(String, Option<String>)>,
}
impl Guard {
    /// Takes the fence the caller sent and fills it in with what holds now.
    pub(crate) fn pinned(tx: &s::StoryTransaction<'_>, fence: s::VisibilityFence, story: Option<&str>) -> s::Result<Self> {
        let fence = fence.pinned(tx)?;
        let story = story
            .map(|id| Ok::<_, s::StoryCoreError>((id.to_owned(), s::active_persona(tx, id)?)))
            .transpose()?;
        Ok(Self { fence, story })
    }
    pub(crate) fn check(&self, tx: &s::StoryTransaction<'_>) -> s::Result<()> {
        self.fence.check(tx)?;
        if let Some((story, persona)) = &self.story {
            if s::active_persona(tx, story)? != *persona {
                return Err(s::STALE_VISIBILITY_EPOCH);
            }
        }
        Ok(())
    }
}

/// Reserves, calls, and settles. A crash in between is settled on the next start through the
/// same `attempt:` prefix that tasks use.
async fn paid<T>(
    store: &StoryStore,
    calls: &Semaphore,
    chosen: &Chosen,
    estimate: i64,
    call: impl Future<Output = Reply<T>>,
    receipt: impl FnOnce(&T) -> Option<(String, String)>,
) -> s::Result<T> {
    let _permit = calls.acquire().await.map_err(|_| s::StoryCoreError::Unavailable)?;
    let key = format!("attempt:{}", s::new_id());
    let (id, reserve) = (chosen.profile.id.clone(), key.clone());
    let pricing = chosen.pricing;
    // A helper search can still be queued after the main reply stopped waiting.
    let settings = store.settings.clone();
    let search = chosen.search_consent.clone();
    let guard = chosen.guard.clone();
    store
        .db
        .execute_control_write(move |tx| {
            if !still_allowed(&settings, search.as_ref()) {
                return Err(DISABLED);
            }
            guard.check(tx)?;
            p::BudgetLedger::reserve(tx, &id, &reserve, "utility", estimate, Utc::now()).map_err(provider_error)
        })
        .await?;
    let guard = chosen.guard.clone();
    let still = store.db.execute_control_read(move |tx| guard.check(tx)).await;
    if !still_allowed(&store.settings, chosen.search_consent.as_ref()) || still.is_err() {
        store
            .db
            .execute_control_write(move |tx| p::BudgetLedger::finish(tx, &key, "released", None, Utc::now()).map_err(provider_error))
            .await?;
        still?;
        return Err(DISABLED);
    }
    let reply = call.await;
    let (status, amount, usage) = match &reply {
        Ok((_, usage)) => {
            let settled = usage.and_then(|u| pricing.settle(&u).ok());
            ("settled", Some(settled.unwrap_or(estimate)), *usage)
        }
        Err(err) if err.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled => ("released", None, None),
        Err(_) => ("unresolved", None, None),
    };
    let completion = reply.as_ref().ok().and_then(|(value, _)| receipt(value));
    store
        .db
        .execute_control_write(move |tx| {
            p::BudgetLedger::finish_with_usage(tx, &key, status, amount, usage.as_ref(), Utc::now()).map_err(provider_error)?;
            if let Some((id, json)) = completion {
                let updated = tx.execute(
                    "UPDATE utility_op_receipts SET status='completed',result_json=? WHERE request_id=? AND status='in_flight'",
                    (json, id),
                )?;
                if updated != 1 {
                    return Err(Domain("IDEMPOTENCY_CONFLICT"));
                }
            }
            Ok(())
        })
        .await?;
    reply.map(|(value, _)| value).map_err(|err| provider_error(err.error))
}

fn still_allowed(settings: &crate::app_settings::AppSettingsService, search: Option<&MemoryModelV1>) -> bool {
    let Some(expected) = search else { return true };
    let current = settings.get();
    current.memory_summaries && current.memory_model.as_ref() == Some(expected)
}

pub(crate) struct Chosen {
    search_consent: Option<MemoryModelV1>,
    pub(crate) guard: Guard,
    profile: p::ProviderProfile,
    key: Option<String>,
    model: String,
    pricing: p::Pricing,
}
async fn choose(store: &StoryStore, choice: &MediaChoiceV1) -> s::Result<Chosen> {
    if !choice.enabled {
        return Err(DISABLED);
    }
    let id = choice.profile_id.clone().ok_or(Domain("PROVIDER_PROFILE_NOT_FOUND"))?;
    let (profile, key) = store.db.execute_read(move |tx| p::profile_metadata(tx, &id).map_err(provider_error)).await?;
    let model = Some(choice.model.trim()).filter(|m| !m.is_empty()).unwrap_or(&profile.default_model).to_owned();
    let pricing = profile.pricing(&model, s::now_ms()).map_err(provider_error)?;
    Ok(Chosen {
        profile,
        key,
        model,
        pricing,
        search_consent: None,
        guard: Guard::default(),
    })
}

/// For a call the app makes by itself, which only needs a few words back.
pub(crate) async fn choose_unasked(store: &StoryStore, choice: MemoryModelV1) -> s::Result<Chosen> {
    let id = choice.profile_id.clone();
    store
        .db
        .execute_read(move |tx| p::BudgetLedger::allow_unasked(tx, &id).map_err(provider_error))
        .await?;
    let mut chosen = asked(store, choice.profile_id.clone(), Some(choice.model.clone())).await?;
    chosen.search_consent = Some(choice);
    chosen.profile.max_output_tokens = chosen.profile.max_output_tokens.min(MAX_SHORT_TOKENS);
    Ok(chosen)
}

pub(crate) async fn write_text(store: &StoryStore, chosen: &Chosen, system: String, text: String) -> s::Result<String> {
    write_text_with(store, chosen, system, text, &CALLS, None).await
}

pub(crate) async fn write_text_with(
    store: &StoryStore,
    chosen: &Chosen,
    system: String,
    text: String,
    calls: &Semaphore,
    limit: Option<std::time::Duration>,
) -> s::Result<String> {
    text_call(store, chosen, system, text, calls, limit, |_| None).await
}

async fn text_call(
    store: &StoryStore,
    chosen: &Chosen,
    system: String,
    text: String,
    calls: &Semaphore,
    limit: Option<std::time::Duration>,
    receipt: impl FnOnce(&String) -> Option<(String, String)>,
) -> s::Result<String> {
    let counter = p::TokenCounter::new(&chosen.profile.provider_kind, &chosen.model);
    let (fixed, input) = (counter.count(&system).saturating_add(16), counter.count(&text).saturating_add(16));
    let output = chosen.profile.max_output_tokens;
    if fixed.saturating_add(input) > chosen.profile.max_context_tokens.saturating_sub(output) {
        return Err(Domain("CONTEXT_LIMIT_EXCEEDED"));
    }
    let estimate = chosen.pricing.estimate_reservation(fixed, input, output).map_err(provider_error)?;
    let adapter = crate::generation::adapter(store, &chosen.profile, chosen.key.as_deref()).map_err(provider_error)?;
    let request = p::GenerateRequest {
        zones: p::PromptZones {
            fixed_system: system,
            zone2_messages: vec![p::Message {
                images: vec![],
                model: false,
                text,
            }],
            ..Default::default()
        },
        model: chosen.model.clone(),
        max_output_tokens: output,
        pricing: Some(chosen.pricing),
        ..Default::default()
    };
    let call = async {
        let mut raw = String::new();
        let cancel = Default::default();
        let mut sink = |piece: p::Piece<'_>| raw.push_str(piece.text());
        let run = adapter.stream_generate(&request, &cancel, &mut sink);
        let usage = match limit {
            Some(d) => tokio::time::timeout(d, run).await.map_err(|_| p::ProviderCallError {
                error: p::ProviderError::Cancelled,
                billing_certainty: p::BillingCertainty::Uncertain,
            })??,
            None => run.await?,
        };
        let mut reader = store.settings.get().reasoning.reader(&chosen.model);
        reader.push(&raw);
        reader.finish();
        Ok((tavern::tidy(reader.answer()), usage))
    };
    checked_text(paid(store, calls, chosen, estimate, call, receipt).await?)
}

fn checked_text(text: String) -> s::Result<String> {
    if text.is_empty() {
        return Err(Domain("PROVIDER_STREAM_ERROR"));
    }
    Ok(text)
}

pub(crate) fn sha(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    format!("{:x}", hash.finalize())
}

pub(crate) async fn cached(store: &StoryStore, source: &str, language: &str) -> s::Result<Option<String>> {
    let key = (source.to_owned(), language.to_owned());
    store
        .db
        .execute_read(move |tx| {
            let mut stmt = tx.prepare("SELECT body FROM translations WHERE source_sha256=? AND language=?")?;
            let mut rows = stmt.query(key)?;
            Ok(rows.next()?.map(|r| r.get::<_, String>(0)).transpose()?)
        })
        .await
}
pub(crate) async fn keep(store: &StoryStore, source: String, language: &str, body: String) -> s::Result<()> {
    let language = language.to_owned();
    store
        .db
        .execute_write(move |tx| {
            tx.execute("INSERT OR REPLACE INTO translations VALUES(?,?,?,?)", (source, language, body, s::now_ms()))?;
            tx.execute(
                "DELETE FROM translations WHERE (source_sha256,language) IN
                 (SELECT source_sha256,language FROM translations ORDER BY created_at DESC LIMIT -1 OFFSET ?)",
                [MAX_TRANSLATIONS],
            )?;
            Ok(())
        })
        .await
}

/// Translations in input order. Finished ones are kept even when a later one fails.
pub async fn translate(store: &StoryStore, input: TranslateInputV1) -> s::Result<Vec<String>> {
    let settings = store.settings.get();
    let language = input.language.unwrap_or(settings.media.translation_language);
    let language = language.trim().to_owned();
    if language.is_empty() || input.texts.len() > MAX_TEXTS {
        return Err(s::INVALID);
    }
    let mut chosen = choose(store, &settings.media.translation).await?;
    let fence = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|e| Domain(code_of(&e.code)))?;
    let story = input.story_id.clone();
    chosen.guard = store.db.execute_read(move |tx| Guard::pinned(tx, fence, story.as_deref())).await?;
    let system = crate::generation::utility_prompts(store, input.story_id)
        .await?
        .translate
        .replace("{{language}}", &language);
    let mut out = vec![];
    for text in input.texts {
        let text = tavern::spoken_text(&text);
        if text.trim().is_empty() {
            out.push(text);
            continue;
        }
        let key = sha(&[&text]);
        if !input.refresh {
            if let Some(body) = cached(store, &key, &language).await? {
                out.push(body);
                continue;
            }
        }
        let body = write_text(store, &chosen, system.clone(), text).await?;
        keep(store, key, &language, body.clone()).await?;
        out.push(body);
    }
    Ok(out)
}

fn client(store: &StoryStore, chosen: &Chosen) -> s::Result<p::MediaClient> {
    let secret = || chosen.profile.credential(store.secrets.as_ref(), chosen.key.as_deref()).map_err(provider_error);
    Ok(match chosen.profile.provider_kind.as_str() {
        "gemini" => p::MediaClient::Studio(secret()?.expose().to_owned()),
        "novelai" => p::MediaClient::NovelAi(secret()?.expose().to_owned()),
        "vertex" => {
            let credential = p::VertexCredential::parse(secret()?.expose(), &chosen.profile.base_url).map_err(provider_error)?;
            let id = chosen.key.as_deref().ok_or(Domain("SECRET_MISSING"))?;
            p::MediaClient::Vertex(p::VertexGeminiAdapter::new(id, credential, &store.auth).map_err(provider_error)?)
        }
        _ => return Err(Domain("MEDIA_UNSUPPORTED")),
    })
}

fn sound_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"RIFF") {
        "audio/wav"
    } else {
        "audio/mpeg"
    }
}

fn person_voice(person: &s::PersonRecord) -> Option<String> {
    let meta: serde_json::Value = serde_json::from_str(&person.meta_json).ok()?;
    Some(meta["voice"].as_str()?.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Sound is cached as files outside the synced blobs, because it can always be made again.
pub async fn speak(store: &StoryStore, input: SpeechInputV1) -> s::Result<(Vec<u8>, &'static str)> {
    let settings = store.settings.get().media;
    let text = tavern::spoken_text(&input.text).trim().to_owned();
    if text.is_empty() || text.chars().count() > MAX_SPEECH_CHARS {
        return Err(s::INVALID);
    }
    let mut chosen = choose(store, &settings.speech).await?;
    let fence = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|e| Domain(code_of(&e.code)))?;
    let (story, channel) = (input.story_id.clone(), input.channel.clone());
    chosen.guard = store
        .db
        .execute_read(move |tx| {
            if let (Some(story), Some(channel)) = (&story, &channel) {
                s::authorize_visibility_scope(tx, story, Some(channel), None)?;
            } else if channel.is_some() {
                return Err(s::INVALID);
            }
            Guard::pinned(tx, fence, story.as_deref())
        })
        .await?;
    let voice = match (input.voice, input.person_id) {
        (Some(voice), _) if !voice.trim().is_empty() => voice,
        (_, Some(id)) => person_voice(&store.db.execute_read(move |tx| s::person(tx, &id)).await?).unwrap_or(settings.voice),
        _ => settings.voice,
    };
    let request = p::SpeechRequest {
        model: chosen.model.clone(),
        text,
        voice,
    };
    let dir = store.data_dir.join(SPEECH_DIR);
    let file = dir.join(sha(&[&chosen.profile.provider_kind, &request.model, &request.voice, &request.text]));
    if let Ok(bytes) = tokio::fs::read(&file).await {
        return Ok((bytes.clone(), sound_type(&bytes)));
    }
    let client = client(store, &chosen)?;
    let estimate = p::estimate_speech(&chosen.pricing, &request).map_err(provider_error)?;
    let call = async { client.speech(&request, &Default::default()).await.map(|m| (m.bytes, m.usage)) };
    let bytes = paid(store, &CALLS, &chosen, estimate, call, |_| None).await?;
    if bytes.is_empty() {
        return Err(Domain("PROVIDER_STREAM_ERROR"));
    }
    // The sound is already paid for, so a full disk only loses the cache.
    let kept = bytes.clone();
    let _ = tokio::task::spawn_blocking(move || keep_speech(&dir, &file, &kept)).await;
    Ok((bytes.clone(), sound_type(&bytes)))
}

fn keep_speech(dir: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let temp = file.with_extension("tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(temp, file)?;
    let mut files = vec![];
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), entry.path()));
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    let mut total = 0u64;
    for (_, len, path) in files {
        total = total.saturating_add(len);
        if total > MAX_SPEECH_CACHE_BYTES {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

/// NovelAI wraps the picture in a ZIP.
fn unwrap_picture(bytes: Vec<u8>) -> s::Result<Vec<u8>> {
    const BAD: s::StoryCoreError = Domain("PROVIDER_STREAM_ERROR");
    if tavern::image_type(&bytes).is_some() {
        return Ok(bytes);
    }
    let mut archive = tavern::Archive::open(std::io::Cursor::new(bytes)).map_err(|_| BAD)?;
    let entry = archive.entries.iter().find(|e| e.is_image()).cloned().ok_or(BAD)?;
    let bytes = archive.read(&entry).map_err(|_| BAD)?;
    tavern::image_type(&bytes).map(|_| bytes).ok_or(BAD)
}

pub async fn draw(store: &StoryStore, input: ImageGenerateInputV1) -> s::Result<ImageGenerateResultV1> {
    let settings = store.settings.get().media;
    let prompt = input.prompt.trim().to_owned();
    let (width, height) = (input.width.unwrap_or(settings.image_width), input.height.unwrap_or(settings.image_height));
    if prompt.is_empty() || !(64..=4096).contains(&width) || !(64..=4096).contains(&height) {
        return Err(s::INVALID);
    }
    let fence = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|e| Domain(code_of(&e.code)))?;
    let (anchor, guard) = match (input.story_id, input.after_seq) {
        (Some(story), Some(seq)) => {
            let seq = seq.parse::<i64>().map_err(|_| s::INVALID)?;
            // Checked before paying, and again before the picture is kept.
            let id = story.clone();
            let (event, guard) = store
                .db
                .execute_read(move |tx| {
                    let event = s::authorize_event_access(tx, &id, seq)?;
                    if event.deleted || event.purged {
                        return Err(s::EVENT_NOT_FOUND);
                    }
                    Ok((event, Guard::pinned(tx, fence, Some(&id))?))
                })
                .await?;
            (Some((story, event)), guard)
        }
        (None, None) => (None, store.db.execute_read(move |tx| Guard::pinned(tx, fence, None)).await?),
        _ => return Err(s::INVALID),
    };
    let mut chosen = choose(store, &settings.image).await?;
    chosen.guard = guard.clone();
    let request = p::ImageRequest {
        model: chosen.model.clone(),
        prompt: match settings.image_style.trim() {
            "" => prompt.clone(),
            style => format!("{prompt}, {style}"),
        },
        negative: input.negative.unwrap_or(settings.image_negative),
        width,
        height,
        seed: input.seed.unwrap_or_else(|| uuid::Uuid::new_v4().as_u128() as u32),
    };
    let client = client(store, &chosen)?;
    let estimate = p::estimate_image(&chosen.pricing, &request).map_err(provider_error)?;
    let call = async { client.image(&request, &Default::default()).await.map(|m| (m.bytes, m.usage)) };
    let bytes = unwrap_picture(paid(store, &CALLS, &chosen, estimate, call, |_| None).await?)?;
    let (mime, _) = tavern::image_type(&bytes).ok_or(s::INVALID)?;
    let blob = Blob::stage(&store.data_dir, mime, &bytes)?;
    let mut result = ImageGenerateResultV1 {
        blob_sha256: blob.sha256.clone(),
        mime_type: mime.into(),
        byte_len: blob.byte_len as u32,
        seed: request.seed,
        event_seq: None,
    };
    let seq = store
        .db
        .execute_write(move |tx| {
            guard.check(tx)?;
            blob.register(tx)?;
            let Some((story, event)) = anchor else {
                s::record_blob_scope(tx, &blob.sha256, "global", None, None, &[])?;
                return Ok(None);
            };
            let persona = guard.story.as_ref().and_then(|(_, p)| p.clone());
            if !s::persona_may_see(persona.as_deref(), &event.channel, &event.audience_ids) {
                return Err(s::STALE_VISIBILITY_EPOCH);
            }
            if s::is_private_channel(&event.channel) {
                s::grant_blob(tx, &blob.sha256, "audience", Some(&story), Some(&event.channel), &event.audience_ids)?;
            } else {
                s::record_blob_scope(tx, &blob.sha256, "story_public", Some(&story), None, &[])?;
            }
            let meta = serde_json::json!({"blobSha256":blob.sha256,"afterSeq":event.seq.to_string()});
            let event = s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: story,
                    uid: None,
                    channel: ILLUSTRATIONS.into(),
                    kind: ILLUSTRATION.into(),
                    audience_ids: persona.iter().cloned().collect(),
                    actor_id: persona,
                    place: None,
                    body: prompt,
                    at_ms: Some(event.at_ms),
                    meta_json: Some(meta.to_string()),
                },
            )?;
            Ok(Some(event.seq.to_string()))
        })
        .await?;
    result.event_seq = seq;
    Ok(result)
}

/// Turns the messages up to `seq` into a picture description, with the translation model.
pub async fn describe_scene(store: &StoryStore, story: String, seq: i64, fence: s::VisibilityFence) -> s::Result<String> {
    let settings = store.settings.get();
    let prompts = crate::generation::utility_prompts(store, Some(story.clone())).await?;
    let mut choice = settings.media.translation;
    // Drawing needs words first, so either switch is consent.
    choice.enabled |= settings.media.image.enabled;
    let mut chosen = choose(store, &choice).await?;
    let (scene, guard) = store
        .db
        .execute_read(move |tx| {
            let guard = Guard::pinned(tx, fence, Some(&story))?;
            let last = s::authorize_event_access(tx, &story, seq)?;
            let sight = s::authorize_visibility_scope(tx, &story, Some(&last.channel), None)?;
            let page = s::timeline_page_for(tx, &story, &sight, Some(seq.saturating_add(1)), None, 6)?;
            let lines = page.events.iter().map(|e| {
                let name = e.actor_name.as_deref().unwrap_or(&e.kind);
                format!("{name}: {}", tavern::event_text(&e.body))
            });
            Ok((lines.collect::<Vec<_>>().join("\n\n"), guard))
        })
        .await?;
    chosen.guard = guard;
    write_text(store, &chosen, prompts.image_prompt, scene).await
}

/// Writes what happened in the chapter that starts at `seq`. 0 is what came before the first one. Asked for by a press, so it needs no switch.
pub async fn summarize_chapter(store: &StoryStore, story: String, seq: i64, profile_id: String, model: Option<String>) -> s::Result<String> {
    let chosen = asked(store, profile_id, model).await?;
    let prompts = crate::generation::utility_prompts(store, Some(story.clone())).await?;
    let chapter = store.db.execute_read(move |tx| crate::generation::chapter_text(tx, &story, seq)).await?;
    if chapter.is_empty() {
        return Err(s::INVALID);
    }
    let system = prompts.chapter_summary.replace("{{language}}", app_language(store));
    write_text(store, &chosen, system, chapter).await
}

const ASIDE_ENTRIES: u32 = 30;
/// Asked for by a command the person ran, so it needs no switch. A request sent again after its
/// answer was lost gets that answer back and is not paid for twice.
pub async fn aside(store: &StoryStore, input: AsideInputV1) -> s::Result<String> {
    use s::rusqlite::OptionalExtension;
    let Some(request) = input.request_id.clone() else {
        return aside_once(store, input, |_| None).await;
    };
    let print = s::payload_hash(&serde_json::json!([
        input.story_id,
        input.channel,
        input.request,
        input.system,
        input.with_story,
        input.profile_id,
        input.model_override
    ]));
    let (id, story) = (request.clone(), input.story_id.clone());
    let fence = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|e| Domain(code_of(&e.code)))?;
    let room = input.channel.clone();
    let cached = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_visibility_scope(tx, &story, Some(&room), None)?;
            let row = tx
                .query_row(
                    "SELECT story_id,request_fingerprint,status,result_json FROM utility_op_receipts WHERE request_id=?",
                    [&id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?)),
                )
                .optional()?;
            match row {
                Some((owner, old, _, _)) if owner != story || old != print => Err(Domain("IDEMPOTENCY_CONFLICT")),
                Some((_, _, status, Some(result))) if status == "completed" => serde_json::from_str(&result).map(Some).map_err(|_| s::INVALID),
                Some(_) => Err(Domain("REQUEST_IN_FLIGHT")),
                None => {
                    tx.execute(
                        "INSERT INTO utility_op_receipts(request_id,op_kind,story_id,request_fingerprint,status,created_at) VALUES(?,'aside',?,?,'in_flight',?)",
                        (&id, &story, &print, s::now_ms()),
                    )?;
                    Ok(None)
                }
            }
        })
        .await?;
    if let Some(text) = cached {
        return checked_text(text);
    }
    // Once the provider answered, a failed settlement must not reopen this
    // request for a second dispatch. Successful settlement stores the tidy answer.
    let mut answered = false;
    let result = aside_once(store, input, |text| {
        answered = true;
        Some((request.clone(), serde_json::json!(text).to_string()))
    })
    .await;
    if result.is_err() && !answered {
        store
            .db
            .execute_write(move |tx| {
                tx.execute("DELETE FROM utility_op_receipts WHERE request_id=? AND status='in_flight'", [request])?;
                Ok(())
            })
            .await?;
    }
    result
}

async fn aside_once(store: &StoryStore, input: AsideInputV1, receipt: impl FnOnce(&String) -> Option<(String, String)>) -> s::Result<String> {
    let mut chosen = asked(store, input.profile_id, input.model_override).await?;
    let fence = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|e| Domain(code_of(&e.code)))?;
    let (id, room) = (input.story_id.clone(), input.channel.clone());
    chosen.guard = store
        .db
        .execute_read(move |tx| {
            s::authorize_visibility_scope(tx, &id, Some(&room), None)?;
            Guard::pinned(tx, fence, Some(&id))
        })
        .await?;
    let system = match input.system.filter(|x| !x.trim().is_empty()) {
        Some(own) => own,
        None => crate::generation::utility_prompts(store, Some(input.story_id.clone())).await?.aside,
    };
    let mut text = input.request;
    if input.with_story {
        let (story, channel) = (input.story_id, input.channel);
        let lines = store
            .db
            .execute_read(move |tx| {
                let sight = s::authorize_visibility_scope(tx, &story, Some(&channel), None)?;
                let page = s::timeline_page_for(tx, &story, &sight, None, None, ASIDE_ENTRIES)?;
                let lines = page.events.iter().map(|e| {
                    let name = e.actor_name.as_deref().unwrap_or("Narration");
                    format!("{name}: {}", tavern::event_text(&e.body))
                });
                Ok(lines.collect::<Vec<_>>().join("\n\n"))
            })
            .await?;
        text = format!("[Story so far]\n{lines}\n\n[Request]\n{text}");
    }
    text_call(store, &chosen, system, text, &CALLS, None, receipt).await
}
pub(crate) async fn asked(store: &StoryStore, profile_id: String, model: Option<String>) -> s::Result<Chosen> {
    let choice = MediaChoiceV1 {
        enabled: true,
        profile_id: Some(profile_id),
        model: model.unwrap_or_default(),
    };
    choose(store, &choice).await
}

/// Error codes that come back from parsing a request, as the story store names them.
fn code_of(code: &str) -> &'static str {
    match code {
        "STALE_VISIBILITY_EPOCH" => "STALE_VISIBILITY_EPOCH",
        _ => "VALIDATION_ERROR",
    }
}

/// The language of the app, as prompts name it.
pub(crate) fn app_language(store: &StoryStore) -> &'static str {
    if store.settings.get().language == "en" {
        "English"
    } else {
        "Korean"
    }
}
/// Who someone is, for requests that are about them.
pub(crate) fn card_words(person: &s::PersonRecord) -> String {
    let card: serde_json::Value = serde_json::from_str(&person.card_json).unwrap_or_default();
    let data = card.get("data").filter(|d| d.is_object()).unwrap_or(&card);
    let told = ["description", "personality", "scenario"].iter().filter_map(|k| data[k].as_str());
    format!("{}\n{}", person.name, told.collect::<Vec<_>>().join("\n"))
}

#[derive(serde::Deserialize)]
struct Habit {
    days: Vec<u32>,
    from: String,
    to: String,
    status: String,
    #[serde(default)]
    place: String,
    #[serde(default)]
    label: String,
}
const MOST_HABITS: usize = 12;
const MOST_LABEL: usize = 60;
/// Rows of a week. A night that goes over midnight becomes two, because the engine keeps days apart.
fn habits(raw: &str) -> Option<Vec<s::schedule::Routine>> {
    let json = raw.get(raw.find('[')?..=raw.rfind(']')?)?;
    let minute = |t: &str| {
        let (h, m) = t.trim().split_once(':')?;
        let at = h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?;
        (at <= 1440).then_some(at)
    };
    let short = |t: &str| t.trim().chars().take(MOST_LABEL).collect::<String>();
    let mut rows = vec![];
    for habit in serde_json::from_str::<Vec<Habit>>(json).ok()?.into_iter().take(MOST_HABITS) {
        let mask = habit.days.iter().filter(|d| (1..=7).contains(*d)).fold(0, |mask, d| mask | 1 << (d - 1));
        let (start, end) = (minute(&habit.from)? % 1440, minute(&habit.to)?);
        if mask == 0 || !["busy", "sleep", "free"].contains(&habit.status.as_str()) || start == end {
            continue;
        }
        let mut add = |mask, start, end| {
            let id = s::new_id();
            rows.push(s::schedule::Routine {
                precedence: id.clone(),
                id,
                scope: "*".into(),
                mask,
                start,
                end,
                status: habit.status.clone(),
                place: short(&habit.place),
                label: short(&habit.label),
            });
        };
        if start < end {
            add(mask, start, end);
        } else {
            add(mask, start, 1440);
            if end > 0 {
                add(((mask << 1) | (mask >> 6)) & 127, 0, end);
            }
        }
    }
    (!rows.is_empty()).then_some(rows)
}
/// Turning on first messages asks for this, so it needs no switch of its own. Whoever has a routine keeps it.
pub async fn write_routine(
    store: &StoryStore,
    story: String,
    person: String,
    profile_id: String,
    model: Option<String>,
    fence: s::VisibilityFence,
) -> s::Result<u32> {
    let id = story.clone();
    let guard = store.db.execute_read(move |tx| Guard::pinned(tx, fence, Some(&id))).await?;
    let mut chosen = asked(store, profile_id, model).await?;
    chosen.guard = guard.clone();
    let prompts = crate::generation::utility_prompts(store, Some(story.clone())).await?;
    let (id, who) = (story.clone(), person.clone());
    let card = store
        .db
        .execute_read(move |tx| {
            if !s::schedule::list_routines(tx, &id, Some(&who))?.is_empty() {
                return Ok(None);
            }
            Ok(Some(card_words(&s::person(tx, &who)?)))
        })
        .await?;
    let Some(card) = card else { return Ok(0) };
    let system = prompts.routine.replace("{{language}}", app_language(store));
    let raw = write_text(store, &chosen, system, card).await?;
    let rows = habits(&raw).ok_or(Domain("ROUTINE_UNREADABLE"))?;
    let count = rows.len() as u32;
    store
        .db
        .execute_write(move |tx| {
            guard.check(tx)?;
            for row in &rows {
                s::schedule::upsert_routine(tx, &story, &person, row)?;
            }
            Ok(())
        })
        .await?;
    Ok(count)
}

#[cfg(test)]
mod habit_tests {
    #[test]
    fn a_week_is_read_from_what_the_model_wrote() {
        let raw = r#"Here: [{"days":[1,7],"from":"23:00","to":"07:00","status":"sleep"},{"days":[2],"from":"09:00","to":"18:00","status":"busy","label":"서점"},{"days":[],"from":"1:00","to":"2:00","status":"busy"},{"days":[1],"from":"10:00","to":"11:00","status":"dancing"}]"#;
        let rows = super::habits(raw).unwrap();
        let shown: Vec<_> = rows.iter().map(|r| (r.mask, r.start, r.end, r.status.as_str(), r.label.as_str())).collect();
        assert_eq!(
            shown,
            [
                (0b1000001, 1380, 1440, "sleep", ""),
                (0b0000011, 0, 420, "sleep", ""),
                (0b0000010, 540, 1080, "busy", "서점")
            ]
        );
        for bad in ["", "no", "]x[", "[]", r#"[{"days":[1],"from":"nine","to":"10:00","status":"busy"}]"#] {
            assert!(super::habits(bad).is_none(), "{bad}");
        }
    }
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod media_tests;
