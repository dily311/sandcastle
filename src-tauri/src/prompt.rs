//! Snapshot reads are confined to the actor. All template processing runs on owned data.
use super::*;
use crate::app_settings::{ReasoningSettingsV1, UtilityPromptsV1};
use serde_json::{json, Value};
use tavern::{RegexContext, RegexPlacement, RegexProcessor};
const LIMIT: s::StoryCoreError = Domain("CONTEXT_LIMIT_EXCEEDED");
const MAX_TEMPLATE_BLOCK_BYTES: usize = 256 * 1024;
const MAX_TOTAL_EXPANDED_TEMPLATE_BYTES: usize = 2 * 1024 * 1024;

pub(super) fn recall_request(e: &s::EventRecord) -> Option<String> {
    if e.kind != "assistant" || s::literal_draft(&e.meta_json) {
        return None;
    }
    tavern::recall_request(&e.body)
}

struct Asset {
    kind: String,
    data: String,
    identity: Value,
}
struct Library(Vec<Asset>);
/// Rooms where people send stickers.
fn on_phone(channel: &str) -> bool {
    channel.starts_with("dm:") || channel.starts_with("group:")
}
/// What the app is set to tell. The preset of the story may say it differently.
#[derive(Clone)]
struct Guidance {
    android_write_gate: crate::story_store::AndroidWriteGate,
    lore_cache: Arc<tavern::LoreCache>,
    prompts: UtilityPromptsV1,
    cards_on: bool,
    /// Whether games are on, so that their values are told and may be changed.
    playing: bool,
    reasoning: ReasoningSettingsV1,
}
impl Guidance {
    fn new(settings: crate::app_settings::AppSettingsV1, store: &StoryStore) -> Self {
        Self {
            android_write_gate: store.android_write_gate.clone(),
            lore_cache: store.lore_cache.clone(),
            prompts: settings.utility_prompts,
            cards_on: settings.story_cards,
            playing: settings.game_enabled,
            reasoning: settings.reasoning,
        }
    }
}
/// The instructions in effect for a story, or for the app when there is none.
pub(crate) async fn utility_prompts(store: &StoryStore, story: Option<String>) -> s::Result<UtilityPromptsV1> {
    let prompts = store.settings.get().utility_prompts;
    let Some(story) = story else { return Ok(prompts) };
    let preset = store.db.execute_read(move |tx| s::story_preset(tx, &story)).await?;
    Ok(match preset.and_then(|data| tavern::parse_preset(data.as_bytes()).ok()) {
        Some(preset) => prompts.under(&preset.utility_prompts),
        None => prompts,
    })
}
/// What the model would be told about music in this story now, with these app-wide instructions.
pub(super) fn bgm_fingerprint(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, prompts: &UtilityPromptsV1) -> s::Result<Option<String>> {
    let story = s::story(tx, &spec.story_id)?;
    let told = match s::story_preset(tx, &spec.story_id)?.and_then(|data| tavern::parse_preset(data.as_bytes()).ok()) {
        Some(preset) => prompts.clone().under(&preset.utility_prompts).bgm,
        None => prompts.bgm.clone(),
    };
    Ok(crate::story_bgm::bgm_prompt_fingerprint(&told, &story.meta_json, &spec.channel, false))
}
/// What a request asks for besides the next reply. It is part of the prompt before anything is
/// counted, so that the budget covers what is really sent.
#[derive(Default, Clone)]
pub(super) struct Direction {
    /// Stands where the words of the person would.
    pub input: Option<String>,
    /// An entry that is left out, because it is about to be replaced.
    pub without: Option<i64>,
    pub script_upto: Option<i64>,
    /// Sends the input alone.
    pub bare: bool,
    /// Only looks at what would be sent, so nothing may be paid for it.
    pub peek: bool,
    /// Not a reply to the person's last words, so nothing is asked to translate them.
    pub no_search: bool,
    /// Writes outside the story itself (ghostwriting or utility prompts), so reply tag instructions stay out.
    pub out_of_story: bool,
    /// What to look for in the memories besides the talk.
    pub words: String,
    /// What is asked for, in the words that the blocks of a preset know it by.
    pub trigger: Trigger,
}
#[derive(Default, Clone, Copy)]
pub(super) enum Trigger {
    #[default]
    Send,
    Continue,
    /// Another try at the last reply, which this app keeps beside the others.
    Again,
    Ghostwrite,
    Quiet,
}
impl Trigger {
    fn wants(self, block: &tavern::PromptBlock) -> bool {
        let known: &[&str] = match self {
            Self::Send => &["normal"],
            Self::Continue => &["continue"],
            Self::Again => &["regenerate", "swipe"],
            Self::Ghostwrite => &["impersonate"],
            Self::Quiet => &["quiet"],
        };
        block.injection_trigger.is_empty() || block.injection_trigger.iter().any(|t| known.contains(&t.as_str()))
    }
}
impl Library {
    fn load(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<Self> {
        let mut owners = if reads_all(spec) {
            s::library_owners(tx, &spec.story_id)?
        } else {
            s::story_host(tx, &spec.story_id)?.map(|h| h.id).into_iter().collect()
        };
        owners.extend(spec.speaker_ids.clone());
        let mut stmt = tx.prepare(
            "SELECT i.kind,i.data_json,i.id,i.scope,i.scope_id,i.sort_order,i.order_key,i.name,b.sort_order
 FROM library_items i LEFT JOIN story_lorebooks b ON i.id=b.lorebook_id AND b.story_id=?1
 WHERE i.enabled AND i.deleted_at IS NULL AND (i.scope!='story' OR i.scope_id=?1)
 AND ((i.kind='preset' AND i.id=(SELECT preset_id FROM story_library_links WHERE story_id=?1))
 OR (i.kind='lorebook' AND (b.story_id IS NOT NULL OR (i.scope='character' AND i.scope_id IN (SELECT value FROM json_each(?2)))))
 OR (?3 AND i.kind='sticker_pack' AND (i.scope!='character' OR i.scope_id IN (SELECT value FROM json_each(?2))))
 OR (i.kind IN ('regex','status_panel') AND (i.scope!='character' OR i.scope_id IN (SELECT value FROM json_each(?2)))))
 ORDER BY i.kind,b.story_id IS NULL,b.sort_order,CASE WHEN b.story_id IS NOT NULL THEN i.id END,
 CASE i.scope WHEN 'global' THEN 0 WHEN 'character' THEN 1 ELSE 2 END,i.sort_order,i.order_key,i.id",
        )?;
        let rows = stmt.query_map((&spec.story_id, json!(owners).to_string(), on_phone(&spec.channel)), |r| {
            let identity = json!([
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<i64>>(8)?
            ]);
            Ok(Asset {
                kind: r.get(0)?,
                data: r.get(1)?,
                identity,
            })
        })?;
        Ok(Self(rows.collect::<std::result::Result<_, _>>()?))
    }
    fn fingerprint(&self) -> s::Result<[u8; 32]> {
        let mut hash = Sha256::new();
        for a in &self.0 {
            let mut data: Value = serde_json::from_str(&a.data).map_err(|_| s::INVALID)?;
            data.sort_all_objects();
            hash.update(json!([a.kind, a.identity, data]).to_string().as_bytes());
        }
        Ok(hash.finalize().into())
    }
}
pub(super) fn library_fingerprint(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<[u8; 32]> {
    Library::load(tx, spec)?.fingerprint()
}
pub(super) fn handoff(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<(String, [u8; 32])> {
    let (recap, hash, _) = handoff_with_seqs(tx, spec)?;
    Ok((recap, hash))
}
fn handoff_with_seqs(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<(String, [u8; 32], Vec<i64>)> {
    let mut recap = String::new();
    let mut hash = Sha256::new();
    let mut seqs = Vec::new();
    if reads_all(spec) {
        let persona: Vec<String> = s::active_persona(tx, &spec.story_id)?.into_iter().collect();
        for e in s::live_handoff(tx, &spec.story_id, &persona)? {
            seqs.push(e.seq);
            // A presentation-only sync revision does not change the conversation.
            let row = json!([e.seq, e.at_ms, e.channel, e.actor_name, tavern::event_text(&e.body)]).to_string();
            hash.update(serde_json::to_vec(&memory_core::extract::source_scope(&e)).map_err(|_| s::INVALID)?);
            hash.update(row.as_bytes());
            line(&mut recap, &row)?;
        }
    }
    Ok((recap, hash.finalize().into(), seqs))
}
const ELSEWHERE: usize = 20;
const ELSEWHERE_CHARS: usize = 300;
/// The latest letters, messages, and calls, for the author.
fn elsewhere(tx: &Tx<'_>, story: &str) -> s::Result<(Vec<String>, Vec<i64>)> {
    // A story that began on the phone also inherits talks with people who are not in it.
    let mut stmt = tx.prepare("SELECT person_id FROM story_cast WHERE story_id=?")?;
    let cast = stmt
        .query_map([story], |r| r.get::<_, String>(0))?
        .map(|id| id.map_err(Into::into))
        .collect::<s::Result<Vec<_>>>()?;
    // Only rooms the person as played now was in. Those of an earlier persona stay theirs.
    let persona = s::active_persona(tx, story)?;
    let mut latest = vec![];
    s::walk_outside(tx, story, "scene", |e| {
        let lived = s::persona_may_see(persona.as_deref(), &e.channel, &e.audience_ids) && !e.channel.starts_with("notice:");
        if lived && !is_note(&e) && s::recallable(&e) && e.audience_ids.iter().all(|id| cast.contains(id)) {
            latest.push(e);
        }
        Ok(latest.len() < ELSEWHERE)
    })?;
    let seqs = latest.iter().map(|e| e.seq).collect();
    Ok((lines(latest), seqs))
}
fn latest_in(tx: &Tx<'_>, story: &str, channel: &str, viewers: &[String]) -> s::Result<(Vec<String>, Vec<i64>)> {
    let mut latest = vec![];
    s::walk_known(tx, story, channel, viewers, (1, i64::MAX), true, |e| {
        if !is_note(&e) {
            latest.push(e);
        }
        Ok(latest.len() < ELSEWHERE)
    })?;
    let seqs = latest.iter().map(|e| e.seq).collect();
    Ok((lines(latest), seqs))
}
/// Two people who text also call each other. Each room hears what was said in the other.
fn other_room(channel: &str) -> Option<String> {
    let key = |prefix: &str| channel.strip_prefix(prefix);
    key("call:p_")
        .map(|k| format!("dm:p_{k}"))
        .or_else(|| key("dm:p_").map(|k| format!("call:p_{k}")))
}
fn lines(latest: Vec<s::EventRecord>) -> Vec<String> {
    let told = latest.iter().rev().map(|e| {
        let place = e.channel.split(':').next().unwrap_or_default();
        let text: String = tavern::event_text(&e.body).chars().take(ELSEWHERE_CHARS).collect();
        format!("({place}) {}: {text}", e.actor_name.as_deref().unwrap_or("Someone"))
    });
    told.collect()
}
/// Whose words come into the prompt, and as what.
struct Card {
    id: String,
    role: &'static str,
    name: String,
    json: String,
    /// Told only when it comes up.
    tie: Option<s::HostTie>,
    /// What their pictures are called.
    pictures: Vec<String>,
}
impl Card {
    fn of(role: &'static str, person: s::PersonRecord) -> Self {
        Self {
            role,
            tie: None,
            pictures: s::EntityAssets::from_meta(&person.meta_json)
                .expressions
                .into_iter()
                .map(|(label, _)| label)
                .collect(),
            id: person.id,
            name: person.name,
            json: person.card_json,
        }
    }
}
fn cards(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, persona: Option<&String>) -> s::Result<(Vec<Card>, bool)> {
    let host = s::story_host(tx, &spec.story_id)?;
    let told_by_host = host.is_some() && reads_all(spec);
    let mut cards: Vec<_> = host.into_iter().map(|h| Card::of("Story", h)).collect();
    let role = if spec.narrator.is_some() || told_by_host { "Character" } else { "Speaker" };
    if told_by_host {
        // Everyone, whoever answers, so that choosing someone does not change what stands first.
        for member in s::list_cast(tx, &spec.story_id)?.into_iter().filter(|c| c.kind != "persona") {
            let person = s::person(tx, &member.person_id)?;
            let tie = s::tie_of(&person).filter(|t| !t.always);
            cards.push(Card { tie, ..Card::of(role, person) });
        }
    } else {
        for id in &spec.speaker_ids {
            cards.push(Card::of(role, s::person(tx, id)?));
        }
    }
    if let Some(id) = persona {
        cards.push(Card::of("Persona", s::person(tx, id)?));
    }
    Ok((cards, told_by_host))
}
fn aliases(tx: &Tx<'_>, story: &str) -> s::Result<Vec<(String, String)>> {
    if s::story_host(tx, story)?.is_none() {
        return Ok(vec![]);
    }
    let mut all = vec![];
    for member in s::list_cast(tx, story)? {
        let tie = s::tie_of(&s::person(tx, &member.person_id)?).unwrap_or_default();
        all.extend(tie.aliases.into_iter().map(|alias| (alias.trim().to_lowercase(), member.name.clone())));
    }
    all.retain(|(alias, _)| !alias.is_empty());
    Ok(all)
}
struct Source {
    recap: String,
    handoff_digest: [u8; 32],
    spec: GenerateTaskSpecV1,
    profile: Option<p::ProviderProfile>,
    viewers: Vec<String>,
    key: Option<String>,
    cards: Vec<Card>,
    told_by_host: bool,
    /// Other names people go by, and the names their memories have.
    aliases: Vec<(String, String)>,
    events: Vec<s::EventRecord>,
    raw_events: Vec<memory_core::recall::RawEvent>,
    recall_request: Option<String>,
    remembering: bool,
    /// There is more before these. They must overflow what fits, or the prompt would miss some.
    cut: bool,
    memory: memory_core::MemorySnapshot,
    memory_fingerprint: [u8; 32],
    library: Library,
    meta: s::RawStoryMeta,
    story_meta_json: String,
    now: i64,
    /// Where the story is now, as far as anyone said.
    place: Option<String>,
    /// The scene of the game that is on, as its title and what it is about.
    scene: Option<(String, String)>,
    cutoff: i64,
    latest: i64,
    speakers: Vec<i64>,
    variables: tavern::VariableState,
    bridges: Vec<tavern::RegexBridgeRule>,
    story_cards: Vec<tavern::StoryCard>,
    author_note: Option<AuthorNote>,
    elsewhere: Vec<String>,
    focus: Option<String>,
}
/// The person's own instruction for this story, kept in its `metaJson`.
#[derive(serde::Deserialize)]
struct AuthorNote {
    text: String,
    /// How many of the latest messages come after it. The new input always does.
    #[serde(default)]
    depth: usize,
}
impl AuthorNote {
    fn of(meta_json: &str) -> Option<Self> {
        let mut meta: Value = serde_json::from_str(meta_json).ok()?;
        let note: Self = serde_json::from_value(meta.get_mut("authorNote")?.take()).ok()?;
        (!note.text.trim().is_empty()).then_some(note)
    }
}
/// Chapter summaries the person wrote, kept in the story's `metaJson` by the chapter's own `seq`.
/// What came before the first chapter is chapter 0.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Chapters {
    summaries: HashMap<String, ChapterSummary>,
}
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct ChapterSummary {
    text: String,
    off: bool,
    /// Optional per-chapter original count. Malformed metadata must not discard its summary.
    recent: Value,
}
pub(crate) const CHAPTER: &str = "chapter";
impl Chapters {
    fn of(meta_json: &str) -> Self {
        let mut meta: Value = serde_json::from_str(meta_json).unwrap_or_default();
        meta.get_mut("chapters").and_then(|v| serde_json::from_value(v.take()).ok()).unwrap_or_default()
    }
    fn summary(&self, seq: i64, default_keep: usize) -> Option<(&str, usize)> {
        let summary = self.summaries.get(&seq.to_string()).filter(|c| !c.off)?;
        let keep = summary.recent.as_u64().filter(|n| (5..=10).contains(n)).map_or(default_keep, |n| n as usize);
        Some((summary.text.trim(), keep)).filter(|(text, _)| !text.is_empty())
    }
}
/// The end of a story, gathered from the newest entry back until it is more than a prompt can hold.
struct Past {
    /// Newest first.
    events: Vec<s::EventRecord>,
    want: usize,
    bytes: usize,
    cutoff: i64,
    /// Every entry after the cutoff counts, unless a new cutoff can already be told from these.
    settled: bool,
}
impl Past {
    fn full(&self) -> bool {
        self.settled && self.bytes >= self.want
    }
    fn add(&mut self, e: s::EventRecord) {
        // Up to two of them may be left out later.
        let new_cutoff = self.events.len() >= KEPT_WHOLE + 2 && e.kind == "assistant";
        self.settled |= e.seq <= self.cutoff || (new_cutoff && e.seq > self.cutoff);
        self.bytes += e.body.len();
        self.events.push(e);
    }
    /// Reads backwards. A finished chapter with a summary is told by it and its latest entries.
    /// The summary tells everything in the chapter, so it is only for the author, who knows it all.
    fn gather(
        tx: &Tx<'_>,
        spec: &GenerateTaskSpecV1,
        viewers: &[String],
        told: Option<(&Chapters, usize)>,
        cutoff: i64,
        want: usize,
    ) -> s::Result<(Vec<s::EventRecord>, bool)> {
        let (id, channel) = (&spec.story_id, &spec.channel);
        let starts = match told {
            Some(_) => chapter_starts(&s::scenes_of_kind(tx, id, CHAPTER)?),
            None => vec![(0, 0, String::new())],
        };
        let mut past = Self {
            events: vec![],
            want,
            bytes: 0,
            cutoff,
            settled: false,
        };
        let mut until = i64::MAX;
        for (from, seq, title) in starts.iter().rev() {
            let range = (from.saturating_add(1), until);
            let finished = until != i64::MAX;
            until = *from;
            if past.full() {
                past.events.reverse();
                return Ok((past.events, true));
            }
            let summary = told.filter(|_| finished).and_then(|(c, keep)| c.summary(*seq, keep));
            let Some((text, keep)) = summary else {
                s::walk_known(tx, id, channel, viewers, range, true, |e| {
                    if !is_note(&e) {
                        past.add(e);
                    }
                    Ok(!past.full())
                })?;
                continue;
            };
            let mut latest = vec![];
            s::walk_known(tx, id, channel, viewers, range, true, |e| {
                if !is_note(&e) {
                    latest.push(e);
                }
                Ok(latest.len() <= keep)
            })?;
            if let Some(told) = latest.get_mut(keep) {
                s::walk_known(tx, id, channel, viewers, range, false, |e| {
                    told.at_ms = e.at_ms;
                    Ok(is_note(&e))
                })?;
                told.kind = "Chapter summary".into();
                told.actor_id = None;
                told.actor_name = None;
                told.meta_json = "{}".into();
                told.body = [title.trim(), text].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
            }
            latest.into_iter().for_each(|e| past.add(e));
        }
        let cut = past.full();
        past.events.reverse();
        Ok((past.events, cut))
    }
}
/// Where chapters begin, as the entry before, their own `seq`, and their title.
fn chapter_starts(all: &[s::EventRecord]) -> Vec<(i64, i64, String)> {
    let mut starts: Vec<_> = all
        .iter()
        .filter(|e| e.kind == CHAPTER)
        .map(s::parse_chapter_marker)
        .map(|m| (m.after_seq, m.seq, m.title))
        .collect();
    starts.sort();
    starts.insert(0, (0, 0, String::new()));
    starts
}
/// Everything said in one chapter, line by line.
pub(crate) fn chapter_text(tx: &Tx<'_>, story: &str, seq: i64) -> s::Result<String> {
    let all = s::timeline(tx, story, Some("scene"), &[], u32::MAX)?.events;
    let starts = chapter_starts(&all);
    let at = starts.iter().position(|c| c.1 == seq).ok_or(s::EVENT_NOT_FOUND)?;
    let (from, until) = (starts[at].0, starts.get(at + 1).map_or(i64::MAX, |c| c.0));
    let lines = all.iter().filter(|e| e.seq > from && e.seq <= until && !is_note(e)).map(|e| {
        let name = e.actor_name.as_deref().unwrap_or("Narration");
        format!("{name}: {}", tavern::event_text(&e.body))
    });
    Ok(lines.collect::<Vec<_>>().join("\n\n"))
}
/// Bookkeeping that is not part of what happened.
pub(crate) fn is_note(e: &s::EventRecord) -> bool {
    s::BOOKKEEPING.contains(&e.kind.as_str())
}
/// How many entries of a summarized chapter stay whole. None while memories and summaries are off.
fn remembering(settings: &crate::app_settings::AppSettingsV1) -> Option<usize> {
    settings.remembers().then_some(settings.chapter_recent as usize)
}
/// `more` asks for that many times what usually fills a prompt.
#[allow(clippy::too_many_arguments)]
fn load(
    tx: &Tx<'_>,
    spec: GenerateTaskSpecV1,
    remembering: Option<usize>,
    more: usize,
    words: &str,
    without: Option<i64>,
    out_of_story: bool,
    playing: bool,
) -> s::Result<Source> {
    let id = &spec.story_id;
    authorize(tx, &spec)?;
    let viewers = effective_viewers(tx, &spec)?;
    let story = s::story(tx, id)?;
    let (profile, key) = if spec.profile_id.is_empty() {
        (None, None)
    } else {
        let (p, k) = p::profile_metadata(tx, &spec.profile_id).map_err(provider_error)?;
        if !p.enabled {
            return Err(s::INVALID);
        }
        (Some(p), k)
    };
    let cutoff = s::library_binding(tx, id)?.cutoff;
    let chapters = Chapters::of(&story.meta_json);
    let told = remembering.filter(|_| reads_all(&spec) && !chapters.summaries.is_empty());
    let want = profile.as_ref().map_or(0, |p| history_share(p) as usize * BYTES_PER_TOKEN).saturating_mul(more);
    let (history, cut) = Past::gather(tx, &spec, &viewers, told.map(|keep| (&chapters, keep)), cutoff, want)?;
    let (recap, handoff_digest, handoff_seqs) = handoff_with_seqs(tx, &spec)?;
    let current = format!("user:{}", spec.effective_user_message_request_id());
    let is_current = |e: &s::EventRecord| !spec.request_id.is_empty() && (e.uid == current || e.origin_uid.as_deref() == Some(current.as_str()));
    let mut excluded_seqs: std::collections::HashSet<i64> = handoff_seqs.into_iter().collect();
    if let Some(w) = without {
        excluded_seqs.insert(w);
    }
    let mut events = Vec::with_capacity(history.len());
    for e in history {
        if is_current(&e) {
            excluded_seqs.insert(e.seq);
            continue;
        }
        if Some(e.seq) == without {
            continue;
        }
        events.push(e);
    }
    let recall_request = if remembering.is_some() && !out_of_story {
        if let Some(target_seq) = without {
            s::winner(tx, id, target_seq)
                .ok()
                .filter(|e| !e.deleted && !e.purged && e.channel == spec.channel && e.kind == "assistant")
                .and_then(|e| recall_request(&e))
        } else {
            let mut last_reply = None;
            s::walk_known(tx, id, &spec.channel, &viewers, (1, i64::MAX), true, |e| {
                if is_current(&e) {
                    return Ok(true);
                }
                if e.kind == "assistant" {
                    last_reply = recall_request(&e);
                    return Ok(false);
                }
                Ok(true)
            })?;
            last_reply
        }
    } else {
        None
    };
    let effective_words = match (words.is_empty(), recall_request.as_deref()) {
        (true, Some(req)) => req.to_owned(),
        (false, Some(req)) => format!("{words}, {req}"),
        (_, None) => words.to_owned(),
    };
    let (elsewhere, elsewhere_seqs) = match other_room(&spec.channel) {
        _ if reads_all(&spec) => elsewhere(tx, id)?,
        Some(other) => latest_in(tx, id, &other, &viewers)?,
        None => (vec![], vec![]),
    };
    excluded_seqs.extend(elsewhere_seqs);
    let (cards, told_by_host) = cards(tx, &spec, story.persona_id.as_ref())?;
    for person in spec.audience_ids.iter().chain(&spec.user_actor_id) {
        s::person_name(tx, person)?;
    }
    let (mut memory, memory_fingerprint) = memories(tx, &spec, &viewers)?;
    if remembering.is_none() {
        memory = Default::default();
    }
    let aliases = aliases(tx, id)?;
    let raw_events = if remembering.is_some() {
        let latest_talk = spec
            .user_message_body
            .as_deref()
            .or_else(|| events.last().map(|e| e.body.as_str()))
            .map(|text| {
                let mut lower = tavern::event_text(text).to_lowercase();
                let extra: Vec<_> = aliases
                    .iter()
                    .filter(|(alias, _)| lower.contains(alias))
                    .map(|(_, name)| name.to_lowercase())
                    .collect();
                if !extra.is_empty() {
                    lower.push(' ');
                    lower.push_str(&extra.join(" "));
                }
                lower
            });
        let query_texts: Vec<String> = latest_talk.into_iter().collect();
        let dest = if reads_all(&spec) { vec![] } else { destination(tx, &spec)? };
        let cast_set = (reads_all(&spec) && came_from_phone(&story))
            .then(|| s::list_cast(tx, id).map(|c| c.into_iter().map(|m| m.person_id).collect::<std::collections::HashSet<_>>()))
            .transpose()?;
        memory_core::recall::find_raw_events(
            tx,
            id,
            &query_texts,
            &effective_words,
            memory_core::recall::RawEventScope {
                excluded: &excluded_seqs,
                viewers: &viewers,
                destination: &dest,
                only_cast: cast_set.as_ref(),
            },
        )?
    } else {
        vec![]
    };
    let followed = spec.narrator.as_ref().and_then(|n| n.focus_id.as_ref().or(story.persona_id.as_ref()));
    let focus = followed.map(|id| s::person_name(tx, id)).transpose()?;
    let library = Library::load(tx, &spec)?;
    let panels = library
        .0
        .iter()
        .filter(|a| a.kind == "status_panel")
        .filter_map(|a| {
            Some(crate::variables::Panel {
                id: a.identity[0].as_str()?.to_owned(),
                name: a.identity[5].as_str()?.to_owned(),
                data: tavern::parse_status_panel(a.data.as_bytes()).ok()?,
            })
        })
        .collect::<Vec<_>>();
    Ok(Source {
        recap,
        handoff_digest,
        meta: s::raw_story_meta(tx, id)?.ok_or(Domain("STORY_NOT_FOUND"))?,
        story_meta_json: story.meta_json.clone(),
        now: story.clock.effective_clock_at_ms,
        place: match &spec.place {
            None if reads_all(&spec) => s::place_before(tx, id, without.unwrap_or(i64::MAX))?,
            told => told.clone(),
        },
        scene: match crate::game::StoryGameMeta::of(&story.meta_json).filter(|g| playing && reads_all(&spec) && !g.scenes.is_empty()) {
            Some(game) => {
                let upto = without.map_or(i64::MAX, |seq| seq.saturating_sub(1));
                let now = game.progress(tx, id, upto, spec.place.as_deref(), false)?.scene;
                let scene = now.and_then(|id| game.scene(&id).map(|s| (s.title.clone(), s.brief.clone())));
                scene.filter(|(title, brief)| !title.trim().is_empty() || !brief.trim().is_empty())
            }
            None => None,
        },
        cutoff,
        cut,
        latest: s::latest_channel_seq(tx, id, &spec.channel)?,
        speakers: s::speaker_latest_seqs(tx, id, &viewers)?,
        library,
        bridges: panels
            .iter()
            .flat_map(|p| &p.data.bridges)
            .take(tavern::MAX_TOTAL_ACTIVE_BRIDGES)
            .cloned()
            .collect(),
        variables: {
            let scope = if reads_all(&spec) {
                crate::variables::VisibilityScope::SceneAll
            } else {
                crate::variables::VisibilityScope::ChannelViewers {
                    channel: &spec.channel,
                    viewers: &viewers,
                }
            };
            let mut readers = destination(tx, &spec)?;
            readers.extend(viewers.iter().cloned());
            crate::variables::told(tx, id, &panels, scope, without.map(|seq| seq.saturating_sub(1)), &readers, playing)?
        },
        story_cards: crate::cards::own_cards(tx, id)?,
        author_note: AuthorNote::of(&story.meta_json),
        elsewhere,
        viewers,
        focus,
        memory,
        memory_fingerprint,
        profile,
        key,
        cards,
        told_by_host,
        aliases,
        events,
        raw_events,
        recall_request,
        remembering: remembering.is_some(),
        spec,
    })
}
/// More than text has. A wrong guess only costs reading a second time.
const BYTES_PER_TOKEN: usize = 8;
/// The most tokens that old entries may take.
fn history_share(profile: &p::ProviderProfile) -> u32 {
    (u64::from(profile.max_context_tokens.saturating_sub(profile.max_output_tokens)) * 3 / 5) as u32
}
/// The newest entries that never become part of the cached history.
const KEPT_WHOLE: usize = 10;
fn compute_effective_epoch_and_cutoff(events: &[s::EventRecord], epoch: i64, cutoff: i64) -> s::Result<(i64, i64, bool)> {
    let after = &events[events.partition_point(|e| e.seq <= cutoff)..];
    if after.len() > 2 * KEPT_WHOLE {
        if let Some(event) = after[..after.len() - KEPT_WHOLE].iter().rev().find(|e| e.kind == "assistant") {
            return Ok((epoch.checked_add(1).ok_or(s::INVALID)?, event.seq, true));
        }
    }
    Ok((epoch, cutoff, false))
}
struct Templates<'a> {
    ctx: RegexContext<'a>,
    /// Presets may set their own values while the prompt is built. Those are not kept.
    variables: tavern::VariableState,
    left: usize,
}
impl Templates<'_> {
    fn expand(&mut self, s: &str) -> s::Result<String> {
        let out = tavern::expand_macros_bounded(s, self.ctx.character, self.ctx.user, self.left.min(MAX_TEMPLATE_BLOCK_BYTES)).ok_or(LIMIT)?;
        let out = if out.contains("::") { self.variables.expand_for_prompt(&out) } else { out };
        self.left = self.left.checked_sub(out.len()).ok_or(LIMIT)?;
        Ok(out)
    }
}
fn line(s: &mut String, block: &str) -> s::Result<()> {
    if s.len().saturating_add(block.len()).saturating_add(1) > MAX_TOTAL_EXPANDED_TEMPLATE_BYTES {
        return Err(LIMIT);
    }
    s.push_str(block);
    s.push('\n');
    Ok(())
}
/// An instruction that is turned off is empty.
fn told_to(s: &mut String, instruction: &str) -> s::Result<()> {
    if instruction.trim().is_empty() {
        return Ok(());
    }
    line(s, instruction)
}
fn preset_blocks(
    preset: &tavern::Preset,
    trigger: Trigger,
    templates: &mut Templates<'_>,
    system: &mut String,
    injections: &mut Vec<(usize, p::Message)>,
) -> s::Result<()> {
    let blocks = &preset.prompts;
    let index: HashMap<_, _> = blocks.iter().map(|p| (p.identifier.as_str(), p)).collect();
    let order = if preset.prompt_order.is_empty() {
        blocks.iter().map(|b| b.identifier.as_str()).collect::<Vec<_>>()
    } else {
        preset.prompt_order.iter().map(String::as_str).collect()
    };
    let mut after = false;
    for key in order {
        if matches!(key, "chatHistory" | "chat_history") {
            after = true;
            continue;
        }
        let Some(b) = index.get(key).filter(|b| b.enabled && !b.marker && !b.content.is_empty() && trigger.wants(b)) else {
            continue;
        };
        let text = templates.expand(&b.content)?;
        if b.injection_position == 1 || after || matches!(key, "post_history_instructions" | "postHistoryInstructions" | "jailbreak") {
            let depth = if b.injection_position == 1 { b.injection_depth as usize } else { 0 };
            injections.push((
                depth,
                p::Message {
                    images: vec![],
                    model: b.role == "assistant",
                    text,
                },
            ));
        } else {
            line(system, &text)?;
        }
    }
    Ok(())
}
/// Earlier cards stay as written while the model may write more of them, and become words when not.
fn told(body: &str, cards_on: bool) -> String {
    if cards_on {
        tavern::strip_variables(body)
    } else {
        tavern::event_text(body)
    }
}
/// Hashes of the pictures shown with a message.
fn pictures(meta_json: &str) -> Vec<p::Picture> {
    let meta: Value = serde_json::from_str(meta_json).unwrap_or_default();
    let hashes = meta["attachments"].as_array().into_iter().flatten().filter_map(Value::as_str);
    hashes.map(picture).collect()
}
fn picture(sha256: &str) -> p::Picture {
    p::Picture {
        sha256: sha256.into(),
        ..Default::default()
    }
}
/// Reads the latest pictures. Older ones are only mentioned, because each is paid for every time.
/// Pictures go to the model only where the room they were shared in may see them.
async fn show_pictures(store: &StoryStore, story: &str, channel: &str, zones: &mut p::PromptZones) {
    let mut left = MAX_ATTACHMENTS;
    for message in zones.zone2_messages.iter_mut().rev() {
        let mut shown = vec![];
        for mut picture in std::mem::take(&mut message.images).into_iter().rev() {
            let (sha, id, room) = (picture.sha256.clone(), story.to_owned(), channel.to_owned());
            let allowed = store
                .db
                .execute_read(move |tx| s::authorize_blob_read(tx, &sha, Some(&id), Some(&room), None))
                .await
                .is_ok();
            let blob = match allowed {
                true => store.sync_context().blob_get(picture.sha256.clone()).await,
                false => Err(s::StoryCoreError::Domain("BLOB_NOT_FOUND")),
            };
            let read = blob.ok().filter(|_| left > 0);
            if let Some((Some(mime), Some(data))) = read.as_ref().map(|b| (b["mimeType"].as_str(), b["dataB64"].as_str())) {
                (picture.mime_type, picture.data) = (mime.into(), data.into());
                shown.push(picture);
                left -= 1;
            } else {
                message.text.push_str("\n(A picture that is no longer shown.)");
            }
        }
        shown.reverse();
        message.images = shown;
    }
}
fn turn(e: &s::EventRecord, depth: usize, ctx: RegexContext<'_>, processor: &RegexProcessor<'_>, cards_on: bool) -> p::Message {
    let model = e.kind == "assistant";
    let placement = if model { RegexPlacement::AiOutput } else { RegexPlacement::UserInput };
    let body = processor.apply_prompt(&told(&e.body, cards_on), placement, &RegexContext { depth: depth as u32, ..ctx });
    p::Message {
        images: pictures(&e.meta_json),
        model,
        text: format!("[{}] {}: {}", s::story_date(e.at_ms), e.actor_name.as_deref().unwrap_or(&e.kind), body),
    }
}
struct Window {
    epoch: i64,
    cutoff: i64,
    rolled: bool,
    split: usize,
    corpus: tavern::LoreMatcher,
    asked: Vec<String>,
    ranked: Ranked,
}
impl Source {
    /// The last thing the person said, after what it may refer to. The same talk always reads the same.
    fn question(&self) -> Option<String> {
        const BEFORE: usize = 4;
        let message = self.spec.user_message_body.as_deref();
        let mut lines: Vec<_> = message.map(|body| format!("User: {}", tavern::event_text(body))).into_iter().collect();
        if message.is_none() && self.events.last()?.kind != "user" {
            return None;
        }
        for e in self.events.iter().rev().take(BEFORE + 1 - lines.len()) {
            let who = if e.kind == "user" {
                "User"
            } else {
                e.actor_name.as_deref().unwrap_or("Story")
            };
            lines.push(format!("{who}: {}", tavern::event_text(&e.body)));
        }
        lines.reverse();
        Some(lines.join("\n"))
    }
    fn window(&self, words: &str, raw_events: &[memory_core::recall::RawEvent]) -> s::Result<Window> {
        let (epoch, cutoff, rolled) = compute_effective_epoch_and_cutoff(&self.events, self.meta.cache_epoch, self.cutoff)?;
        let split = self.events.iter().rposition(|e| e.seq <= cutoff && e.kind == "assistant").map_or(0, |i| i + 1);
        let corpus = ranking_corpus(&self.events[split..], &self.spec);
        let mut asked = corpus.folded().to_vec();
        for text in &mut asked {
            let known = self.aliases.iter().filter(|(alias, _)| text.contains(alias));
            let names: Vec<_> = known.map(|(_, name)| name.to_lowercase()).collect();
            text.push('\n');
            text.push_str(&names.join(" "));
        }
        let ranked = Ranked::new(&self.memory, raw_events, &asked, words, self.now);
        Ok(Window {
            epoch,
            cutoff,
            rolled,
            split,
            corpus,
            asked,
            ranked,
        })
    }
}
/// Nothing when more of the past is needed to fill the prompt.
fn assemble_generation(source: Source, guidance: Guidance, direction: Direction) -> s::Result<Option<Prepared>> {
    let effective_words = match (direction.words.is_empty(), source.recall_request.as_deref()) {
        (true, Some(req)) => req.to_owned(),
        (false, Some(req)) => format!("{}, {req}", direction.words),
        (_, None) => direction.words.clone(),
    };
    let Window {
        epoch,
        cutoff,
        rolled,
        split,
        mut corpus,
        asked,
        mut ranked,
    } = source.window(&effective_words, &[])?;
    let question = source.question().filter(|_| !direction.bare && !direction.no_search);
    let Source {
        recap,
        handoff_digest,
        spec,
        profile,
        viewers,
        key,
        cards,
        told_by_host,
        events,
        raw_events,
        recall_request,
        remembering: is_remembering,
        memory,
        memory_fingerprint,
        library,
        meta,
        story_meta_json,
        now,
        place,
        scene,
        latest,
        speakers,
        variables,
        bridges,
        story_cards,
        author_note,
        elsewhere,
        focus,
        cut,
        ..
    } = source;
    let cards_on = guidance.cards_on;
    let (old, recent) = events.split_at(split);
    let mut profile = profile.ok_or(s::INVALID)?;
    let library_fingerprint = library.fingerprint()?;
    let narrated = spec.narrator.is_some();
    let character = match cards.first() {
        Some(host) if told_by_host => host.name.clone(),
        _ => cards
            .iter()
            .find(|c| c.role == "Speaker" || c.role == "Character")
            .map_or("Narrator".into(), |c| c.name.clone()),
    };
    let user = cards.iter().find(|c| c.role == "Persona").map_or("User".into(), |c| c.name.clone());
    let ctx = RegexContext {
        character: &character,
        user: &user,
        depth: 0,
    };
    let sections = variables.prompt_sections();
    let mut templates = Templates {
        ctx,
        variables,
        left: MAX_TOTAL_EXPANDED_TEMPLATE_BYTES,
    };
    let mut preset = None;
    let mut rules = vec![];
    let mut global_end = 0;
    let mut books = vec![];
    let mut packs = vec![];
    for a in library.0 {
        let bytes = a.data.as_bytes();
        match a.kind.as_str() {
            "preset" => preset = tavern::parse_preset(bytes).ok(),
            "regex" => {
                rules.extend(tavern::parse_regex_scripts(bytes).map_err(|_| s::INVALID)?);
                if a.identity[1] == "global" {
                    global_end = rules.len();
                }
                if rules.len() > tavern::MAX_RULES {
                    return Err(s::INVALID);
                }
            }
            "sticker_pack" => {
                let name = a.identity[5].as_str().unwrap_or_default().to_owned();
                packs.push((name, tavern::parse_sticker_pack(bytes).map_err(|_| s::INVALID)?));
            }
            "lorebook" => {
                let name = a.identity[5].as_str().unwrap_or_default().to_owned();
                books.push((name, tavern::parse_lorebook(bytes).map_err(|_| s::INVALID)?));
            }
            _ => {}
        }
    }
    let prompts = match &preset {
        Some(preset) => {
            crate::cards::insert_preset_rules(&mut rules, global_end, preset);
            if rules.len() > tavern::MAX_RULES {
                return Err(s::INVALID);
            }
            guidance.prompts.under(&preset.utility_prompts)
        }
        None => guidance.prompts,
    };
    let processor = RegexProcessor(&rules);
    let mut injections = vec![];
    let mut system = String::new();
    if let Some(p) = &preset {
        preset_blocks(p, direction.trigger, &mut templates, &mut system, &mut injections)?;
        if let Some(n) = p.max_tokens.filter(|n| *n > 0) {
            profile.max_output_tokens = profile.max_output_tokens.min(n)
        }
    } else if !narrated {
        line(&mut system, "Continue the story in character as the listed speakers.")?;
    }
    if let Some(narrator) = &spec.narrator {
        let focus = focus.as_deref().unwrap_or("the people in the scene");
        let words = match narrator.view {
            NarratorViewV1::Omniscient => &prompts.narrator_omniscient,
            NarratorViewV1::Limited => &prompts.narrator_limited,
            NarratorViewV1::Observer => &prompts.narrator_observer,
            NarratorViewV1::FirstPerson => &prompts.narrator_first_person,
        }
        .replace("{{focus}}", focus);
        told_to(&mut system, &templates.expand(&words)?)?;
    } else if reads_all(&spec) {
        told_to(&mut system, &templates.expand(&prompts.author)?)?;
    }
    if told_by_host {
        let names: Vec<_> = cards.iter().filter(|c| c.role == "Character").map(|c| c.name.as_str()).collect();
        let words = templates.expand(&prompts.speakers)?;
        told_to(&mut system, &words.replace("{{names}}", &names.join(", ")))?;
    }
    let mut post = vec![];
    let mut came_up = String::new();
    for card in &cards {
        let system = match &card.tie {
            Some(tie) if !s::comes_up(&card.name, tie, corpus.folded()) => continue,
            Some(_) => &mut came_up,
            None => &mut system,
        };
        // In the words about someone, the character is that person.
        let own = matches!(card.role, "Speaker" | "Character");
        templates.ctx.character = if own { &card.name } else { &character };
        line(system, &format!("{} {}", card.role, templates.expand(&card.name)?))?;
        let v: Value = serde_json::from_str(&card.json).map_err(|_| s::INVALID)?;
        let data = v.get("data").filter(|a| a.is_object()).unwrap_or(&v);
        for k in [
            "description",
            "personality",
            "scenario",
            "mes_example",
            "system_prompt",
            "post_history_instructions",
            "summary",
            "bio",
        ] {
            if let Some(t) = data[k].as_str().filter(|s| !s.is_empty()) {
                let block = templates.expand(t)?;
                if k == "post_history_instructions" {
                    post.push((
                        0,
                        p::Message {
                            images: vec![],
                            model: false,
                            text: block,
                        },
                    ));
                } else {
                    line(system, &block)?;
                }
            }
        }
    }
    templates.ctx.character = &character;
    let stickers = crate::packs_io::sticker_lines(&packs);
    if !stickers.is_empty() {
        told_to(&mut system, &prompts.stickers.replace("{{stickers}}", &stickers.join(", ")))?;
    }
    match spec.channel.split_once(':') {
        Some(("call", _)) => told_to(&mut system, &prompts.call)?,
        Some(("dm" | "group", _)) => told_to(&mut system, &prompts.transfer)?,
        _ => {}
    }
    if cards_on {
        let or_none = |lines: Vec<String>, between: &str| if lines.is_empty() { "none".to_owned() } else { lines.join(between) };
        let own = story_cards.iter().map(|c| format!("\n- {}", c.prompt_line())).collect();
        let pictures = cards
            .iter()
            .filter(|c| c.tie.is_none() && matches!(c.role, "Speaker" | "Character") && !c.pictures.is_empty())
            .map(|c| format!("{} ({})", c.name, c.pictures.join(", ")))
            .collect();
        let words = prompts.cards.replace("{{cards}}", &or_none(own, ""));
        told_to(&mut system, &words.replace("{{images}}", &or_none(pictures, "; ")))?;
    }
    if is_remembering && !direction.bare && !direction.out_of_story {
        told_to(&mut system, &prompts.recall)?;
        told_to(&mut system, &prompts.notes)?;
    }
    let bgm = crate::story_bgm::bgm_prompt(&prompts.bgm, &story_meta_json, &spec.channel, direction.out_of_story || direction.bare);
    if let Some(told) = &bgm {
        told_to(&mut system, told)?;
    }
    injections.extend(post);
    if let Some(note) = author_note {
        let text = templates.expand(&note.text)?;
        injections.push((
            note.depth.saturating_add(1),
            p::Message {
                images: vec![],
                model: false,
                text,
            },
        ));
    }
    let clock = s::local_time(now).ok_or(s::INVALID)?;
    let delta = events.last().map_or(0, |e| now.saturating_sub(e.at_ms));
    let mut dynamic = format!("Story time: {} (delta {delta} ms)\n", clock.format("%Y-%m-%dT%H:%M:%S%.3f"));
    if let Some(place) = &place {
        line(&mut dynamic, &format!("Place: {place}"))?;
    }
    if let Some((title, brief)) = scene.filter(|_| !direction.out_of_story && !direction.bare) {
        let words = prompts.game_scene.replace("{{title}}", title.trim()).replace("{{brief}}", brief.trim());
        told_to(&mut dynamic, &templates.expand(&words)?)?;
    }
    dynamic.push_str(&came_up);
    let (mut constant, mut keyword) = (0, 0);
    for (_, book) in &mut books {
        book.entries.sort_by(|a, b| {
            b.order
                .cmp(&a.order)
                .then_with(|| match (a.uid.parse::<i64>(), b.uid.parse::<i64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => a.uid.cmp(&b.uid),
                })
                .then_with(|| a.uid.cmp(&b.uid))
                .then_with(|| a.content.cmp(&b.content))
        });
    }
    let entries = books.iter().flat_map(|(_, book)| &book.entries).collect::<Vec<_>>();
    let mut decisions = corpus.evaluate(&guidance.lore_cache, &entries).into_iter();
    let mut lore_report = ipc::LoreReportV1::default();
    for (name, book) in books {
        for e in book.entries {
            match decisions.next().ok_or(s::INVALID)? {
                Ok(true) => {}
                Ok(false) => continue,
                Err(issue) => {
                    lore_report.skipped += 1;
                    if lore_report.examples.len() < 12 {
                        let label = if e.comment.trim().is_empty() { &e.uid } else { &e.comment };
                        lore_report.examples.push(ipc::SkippedLoreV1 {
                            book: name.chars().take(80).collect(),
                            entry: label.chars().take(80).collect(),
                            reason: match issue {
                                tavern::LoreIssue::Invalid => ipc::LoreIssueV1::Invalid,
                                tavern::LoreIssue::Limit => ipc::LoreIssueV1::Limit,
                                tavern::LoreIssue::Budget => ipc::LoreIssueV1::Budget,
                            },
                        });
                    }
                    continue;
                }
            }
            let text = processor.apply_world_info(&templates.expand(&e.content)?, &ctx);
            if e.constant {
                line(&mut system, &text)?;
                constant += 1;
            } else {
                line(&mut dynamic, &text)?;
                keyword += 1;
            }
        }
    }
    if !elsewhere.is_empty() {
        line(&mut dynamic, "Outside the scene, known only to those who were part of it:")?;
        for told in &elsewhere {
            line(&mut dynamic, told)?;
        }
    }
    if !recap.is_empty() {
        line(&mut dynamic, "Recent handoff:")?;
        let handoff = prompts.handoff_recap.trim();
        if !handoff.is_empty() && handoff != UtilityPromptsV1::default().handoff_recap {
            line(&mut dynamic, &format!("Handoff guidance: {handoff}"))?;
        }
        line(&mut dynamic, &recap)?;
    }
    let custom = prompts.variables != UtilityPromptsV1::default().variables;
    if sections.native_has_writable || custom {
        if !sections.native_lines.is_empty() || (custom && !sections.bridge_lines.is_empty()) {
            told_to(&mut dynamic, &prompts.variables.replace("{{variables}}", &sections.native_lines.join("\n")))?;
        }
        if !sections.bridge_lines.is_empty() && !prompts.variables.trim().is_empty() {
            line(&mut dynamic, "Current story state (read-only):")?;
            line(&mut dynamic, &sections.bridge_lines.join("\n"))?;
        }
    } else if !sections.native_lines.is_empty() || !sections.bridge_lines.is_empty() {
        line(&mut dynamic, "Current story state (read-only):")?;
        for entry in sections.native_lines.iter().chain(&sections.bridge_lines) {
            line(&mut dynamic, entry)?;
        }
    }
    if let (true, [only]) = (told_by_host && !narrated, spec.speaker_ids.as_slice()) {
        if let Some(card) = cards.iter().find(|c| c.id == *only) {
            line(&mut dynamic, &format!("In this reply only {} speaks.", card.name))?;
        }
    }
    line(&mut dynamic, "Memory:")?;
    let history = old
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut told = turn(e, old.len() - 1 - i, ctx, &processor, cards_on);
            for _ in std::mem::take(&mut told.images) {
                told.text.push_str("\n(A picture that is no longer shown.)");
            }
            told
        })
        .collect::<Vec<_>>();
    let model = spec.model_override.as_deref().unwrap_or(&profile.default_model);
    let counter = p::TokenCounter::new(&profile.provider_kind, model);
    if cut && !direction.bare && history.iter().fold(0u32, |n, m| n.saturating_add(m.tokens(counter))) <= history_share(&profile) {
        return Ok(None);
    }
    let recent_msgs: Vec<p::Message> = recent
        .iter()
        .enumerate()
        .map(|(i, e)| {
            turn(
                e,
                recent.len() - 1 - i + usize::from(spec.user_message_body.is_some()),
                ctx,
                &processor,
                cards_on,
            )
        })
        .collect();
    let input = spec
        .user_message_body
        .as_deref()
        .map(|s| processor.apply_prompt(&told(s, cards_on), RegexPlacement::UserInput, &ctx))
        .or(direction.input)
        .unwrap_or_else(|| "Continue the story.".into());
    if direction.bare {
        injections.clear();
    }
    let input_images: Vec<p::Picture> = spec.attachments.iter().map(|sha| picture(sha)).collect();
    let others = injections.iter().fold(
        p::Message {
            images: vec![],
            model: false,
            text: input.clone(),
        }
        .tokens(counter),
        |n, (_, m)| n.saturating_add(m.tokens(counter)),
    );
    let mandatory_with_images = injections.iter().fold(
        p::Message {
            images: input_images.clone(),
            model: false,
            text: input.clone(),
        }
        .tokens(counter),
        |n, (_, m)| n.saturating_add(m.tokens(counter)),
    );
    if !direction.bare && !raw_events.is_empty() {
        let (kept_old, kept_recent) = p::PromptZones::window_counts(
            (&system, &dynamic),
            &ranked.told,
            &history,
            &recent_msgs,
            mandatory_with_images,
            &profile,
            model,
        )
        .map_err(provider_error)?;
        let mut in_window = std::collections::HashSet::with_capacity(kept_old + kept_recent);
        for e in &old[old.len().saturating_sub(kept_old)..] {
            if e.kind != "Chapter summary" {
                in_window.insert(e.seq);
            }
        }
        for e in &recent[recent.len().saturating_sub(kept_recent)..] {
            if e.kind != "Chapter summary" {
                in_window.insert(e.seq);
            }
        }
        let unseen: Vec<_> = raw_events.into_iter().filter(|ev| !in_window.contains(&ev.seq)).collect();
        if !unseen.is_empty() {
            ranked = Ranked::new(&memory, &unseen, &asked, &effective_words, now);
        }
    }
    let other_count = injections.len() + 1;
    let parts = if direction.bare {
        p::PromptInput {
            system: "You are a helpful assistant.".into(),
            input,
            ..Default::default()
        }
    } else {
        p::PromptInput {
            system,
            dynamic,
            memories: ranked.told.clone(),
            history,
            recent: recent_msgs,
            input,
            input_images,
            injections,
        }
    };
    let (mut request, mut diag, plan, selected) = p::PromptZones::assemble_for(parts, &profile, model, epoch).map_err(provider_error)?;
    if let Some(req_words) = recall_request.as_deref().filter(|_| !direction.bare && !direction.out_of_story) {
        let found_any = selected
            .iter()
            .any(|&i| memory_core::recall::has_matching_terms(&ranked.told[i].text, req_words));
        if !found_any {
            const NOT_FOUND: &str = "Recall check: Nothing matching the previous recall request was found in the record.\n";
            request.zones.dynamic_context.push_str(NOT_FOUND);
            diag.dynamic_tokens = diag.dynamic_tokens.saturating_add(counter.count(NOT_FOUND));
        }
    }
    request.temperature_milli = spec
        .temperature_milli
        .or_else(|| preset.as_ref()?.temperature.map(|v| (v * 1000.0).round() as u32));
    request.top_p = preset.as_ref().and_then(|v| v.top_p).map(|v| v as f32);
    request.top_k = preset.as_ref().and_then(|v| v.top_k).and_then(|n| n.try_into().ok());
    request.thinking_level = spec.thinking_level.clone();
    request.show_thoughts = true;
    let pricing = profile.pricing(&request.model, s::now_ms()).map_err(provider_error)?;
    request.pricing = Some(pricing);
    let estimate = pricing
        .estimate_reservation(diag.prefix_tokens, diag.dynamic_tokens, request.max_output_tokens)
        .map_err(provider_error)?;
    let short = plan
        .bucket1_used_tokens
        .saturating_sub(p::memory_tokens(counter, &ranked.told, p::Share::Pinned));
    let question = question.filter(|_| selected.len() < ranked.told.len());
    let recall = ranked.accept(counter, now, short, plan.bucket2_dynamic_budget, &selected);
    let told = || request.zones.zone1_history.iter().chain(&request.zones.zone2_messages);
    let history = HistoryShare {
        tokens: told().fold(0u32, |n, m| n.saturating_add(m.tokens(counter))).saturating_sub(others),
        messages: told().count().saturating_sub(other_count) as u32,
    };
    let snapshot = GenerationSnapshot {
        android_write_gate: guidance.android_write_gate,
        handoff_digest,
        recall,
        notes_enabled: is_remembering,
        viewers,
        spec,
        clock: meta.clock,
        latest_channel_seq: latest,
        speaker_latest_seqs: speakers,
        memory_fingerprint,
        library_fingerprint,
        bgm_prompt_fingerprint: bgm.as_deref().map(crate::story_bgm::fingerprint),
        diag,
    };
    Ok(Some(Prepared {
        scripts: Default::default(),
        snapshot,
        request,
        pricing,
        estimate,
        plan,
        history,
        profile,
        key,
        defs: templates.variables.defs,
        character,
        user,
        rules,
        bridges,
        reasoning: guidance.reasoning,
        constant,
        keyword,
        lore_report,
        fallback: preset.is_none(),
        rollover: rolled.then_some(cutoff),
        question,
    }))
}
impl Prepared {
    fn apply_scripts(&mut self, mut scripts: crate::script_runtime::PromptScripts) -> s::Result<()> {
        let diag = &mut self.snapshot.diag;
        let zones = &mut self.request.zones;
        if self.scripts.script_state_hash.is_some() {
            zones.dynamic_context.truncate(self.scripts.base_bytes);
            diag.dynamic_tokens = self.scripts.base_tokens;
        }
        scripts.base_bytes = zones.dynamic_context.len();
        scripts.base_tokens = diag.dynamic_tokens;
        if !scripts.results.is_empty() {
            let counter = p::TokenCounter::new(&self.profile.provider_kind, &self.request.model);
            for result in &mut scripts.results {
                let text: String = result
                    .effects
                    .iter()
                    .filter_map(|e| match e {
                        script_core::ScriptEffect::Prompt { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                if !zones.append_script_prompt(&text, counter, diag, self.plan.available_tokens) {
                    result.reason = Some("prompt_token_limit".into());
                }
            }
        }
        if scripts.script_state_hash.is_some() || self.scripts.script_state_hash.is_some() {
            self.estimate = self
                .pricing
                .estimate_reservation(diag.prefix_tokens, diag.dynamic_tokens, self.request.max_output_tokens)
                .map_err(provider_error)?;
        }
        self.scripts = scripts;
        Ok(())
    }

    pub(super) async fn refresh_scripts(&mut self, store: &StoryStore) -> s::Result<bool> {
        let Some(scripts) =
            crate::script_runtime::before_generate(store, &self.snapshot.spec, &self.snapshot.viewers, self.scripts.upto, Some(&self.scripts)).await?
        else {
            return Ok(false);
        };
        self.apply_scripts(scripts)?;
        Ok(true)
    }
}

pub(super) async fn prepare(store: &StoryStore, spec: GenerateTaskSpecV1) -> s::Result<Prepared> {
    prepare_directed(store, spec, Direction::default()).await
}
async fn assemble(store: &StoryStore, spec: GenerateTaskSpecV1, remembering: Option<usize>, guidance: Guidance, direction: Direction) -> s::Result<Prepared> {
    let mut more = 1;
    loop {
        let (spec, guidance, direction) = (spec.clone(), guidance.clone(), direction.clone());
        let words = direction.words.clone();
        let (without, playing) = (direction.without, guidance.playing);
        let out_of_story = direction.out_of_story || direction.bare;
        let mut source = store
            .db
            .execute_read(move |tx| load(tx, spec, remembering, more, &words, without, out_of_story, playing))
            .await?;
        source.events.retain(|e| Some(e.seq) != direction.without);
        let made = tokio::task::spawn_blocking(move || assemble_generation(source, guidance, direction));
        if let Some(prepared) = made.await.map_err(|_| s::INVALID)?? {
            return Ok(prepared);
        }
        more = more.saturating_mul(4);
    }
}
/// Puts a prompt together. When some memories were left out of it, looks once more for the ones that fit.
async fn search(store: &StoryStore, spec: GenerateTaskSpecV1, mut direction: Direction) -> s::Result<Prepared> {
    let settings = store.settings.get();
    let remembering = remembering(&settings);
    let guidance = Guidance::new(settings, store);
    let prepared = assemble(store, spec.clone(), remembering, guidance.clone(), direction.clone()).await?;
    let Some(question) = prepared.question.clone() else {
        return Ok(prepared);
    };
    let fence = super::spec_fence(&spec)?;
    match crate::memory_search::words(store, &spec.story_id, question, !direction.peek, fence).await {
        Some(words) if !words.is_empty() => {
            direction.words = words;
            assemble(store, spec, remembering, guidance, direction).await
        }
        _ => Ok(prepared),
    }
}
pub(super) async fn prepare_directed(store: &StoryStore, spec: GenerateTaskSpecV1, direction: Direction) -> s::Result<Prepared> {
    let remember = !direction.peek && !direction.out_of_story;
    let upto = direction.without.map(|n| n.saturating_sub(1)).or(direction.script_upto);
    let mut prepared = search(store, spec, direction).await?;
    // Only the final selection gets a script suffix, including after a second memory search.
    if let Some(scripts) = crate::script_runtime::before_generate(store, &prepared.snapshot.spec, &prepared.snapshot.viewers, upto, None).await? {
        prepared.apply_scripts(scripts)?;
    }
    let (story, channel) = (prepared.snapshot.spec.story_id.clone(), prepared.snapshot.spec.channel.clone());
    show_pictures(store, &story, &channel, &mut prepared.request.zones).await;
    if remember {
        let spec = &prepared.snapshot.spec;
        let mut reports = store.last_lore.lock().await;
        reports.retain(|(id, channel, _)| id != &spec.story_id || channel != &spec.channel);
        if prepared.lore_report.skipped > 0 {
            reports.push_front((spec.story_id.clone(), spec.channel.clone(), prepared.lore_report.clone()));
            reports.truncate(32);
        }
    }
    Ok(prepared)
}
pub(crate) async fn preview_prompt(store: &StoryStore, spec: GenerateTaskSpecV1) -> s::Result<ipc::PromptPreviewV1> {
    let spec = validate(spec).map_err(|_| s::INVALID)?;
    let peek = Direction {
        peek: true,
        ..Default::default()
    };
    let a = prepare_directed(store, spec, peek).await?;
    let last_lore_report = store
        .last_lore
        .lock()
        .await
        .iter()
        .find(|(id, channel, _)| id == &a.snapshot.spec.story_id && channel == &a.snapshot.spec.channel)
        .map(|(_, _, report)| report.clone())
        .unwrap_or_default();
    let input_tokens = a.snapshot.diag.prefix_tokens.saturating_add(a.snapshot.diag.dynamic_tokens);
    let kind = a.profile.provider_kind;
    let model = a.request.model;
    Ok(ipc::PromptPreviewV1 {
        script_omissions: a
            .scripts
            .results
            .iter()
            .filter_map(|r| {
                let reason = r.reason.clone()?;
                Some(ipc::ScriptPromptOmissionV1 {
                    script_id: r.script_id.clone(),
                    reason,
                    prompt_bytes: r.prompt_bytes,
                })
            })
            .collect(),
        script_notices: a
            .scripts
            .results
            .iter()
            .flat_map(|r| &r.effects)
            .filter_map(|e| match e {
                script_core::ScriptEffect::Notice { text } => Some(text.clone()),
                _ => None,
            })
            .collect(),
        story_id: a.snapshot.spec.story_id,
        provider_kind: serde_json::from_value(Value::String(kind.clone())).map_err(|_| s::INVALID)?,
        min_cache_tokens: p::provider_min_cache_tokens(&kind, &model),
        resolved_model: model,
        cache_epoch: a.snapshot.diag.epoch.to_string(),
        prefix_hash: a.snapshot.diag.prefix_hash,
        zone1_system: a.request.zones.fixed_system,
        zone1_history_count: a.request.zones.zone1_history.len() as u32,
        zone2_dynamic_summary: a.request.zones.dynamic_context,
        triggered_constant_lore_count: a.constant,
        triggered_keyword_lore_count: a.keyword,
        lore_report: a.lore_report,
        last_lore_report,
        fallback_preset_used: a.fallback,
        plan: a.plan.try_into().map_err(|_| s::INVALID)?,
        estimated_microusd: a.estimate.to_string(),
        input_tokens,
        history_tokens: a.history.tokens,
        history_messages: a.history.messages,
        max_output_tokens: a.request.max_output_tokens,
        max_context_tokens: a.profile.max_context_tokens,
    })
}

fn ranking_corpus(events: &[s::EventRecord], spec: &GenerateTaskSpecV1) -> tavern::LoreMatcher {
    let messages = events.iter().map(|e| &e.body).chain(&spec.user_message_body);
    tavern::LoreMatcher::new(messages.map(|s| tavern::event_text(s)).collect())
}

// Keep the global rank alongside each bucket so that independently budgeted
// records can be emitted and audited in the same priority order.
pub(super) struct Recall {
    now: i64,
    short: u32,
    recalled: u32,
    formatted_block: String,
    estimated_tokens: u32,
    pub(super) used_memories: Vec<memory_core::recall::UsedMemoryRef>,
}
impl Recall {
    /// What a stopped try had recalled, kept with its words.
    pub(super) fn kept(used_memories: Vec<memory_core::recall::UsedMemoryRef>) -> Self {
        Self {
            now: 0,
            short: 0,
            recalled: 0,
            formatted_block: String::new(),
            estimated_tokens: 0,
            used_memories,
        }
    }
    pub(super) fn into_preview(self, story_id: String) -> ipc::MemoryRecallPreviewV1 {
        ipc::MemoryRecallPreviewV1 {
            story_id,
            effective_clock_at_ms: self.now.to_string(),
            short_term_budget_tokens: self.short,
            recalled_budget_tokens: self.recalled,
            estimated_tokens: self.estimated_tokens,
            formatted_block: self.formatted_block,
            used_memories: self.used_memories.into_iter().map(Into::into).collect(),
        }
    }
}
/// The memories in the order they are told, and what each of them is.
#[derive(Default)]
struct Ranked {
    told: Vec<p::Remembered>,
    references: Vec<memory_core::recall::UsedMemoryRef>,
}
impl Ranked {
    fn new(snapshot: &memory_core::MemorySnapshot, raw_events: &[memory_core::recall::RawEvent], corpus: &[String], words: &str, now: i64) -> Self {
        let (told, references) = memory_core::recall::rank_and_format_with_events(snapshot, raw_events, corpus, words, now)
            .into_iter()
            .map(|r| {
                let share = if r.pinned {
                    p::Share::Pinned
                } else if r.reference.memory_kind == "short_term_note" {
                    p::Share::ShortTerm
                } else if r.promise {
                    p::Share::Promise
                } else {
                    p::Share::Recalled
                };
                let told = p::Remembered {
                    share,
                    order: r.order,
                    head: r.head,
                    day: r.day,
                    text: r.text,
                };
                (told, r.reference)
            })
            .unzip();
        Self { told, references }
    }
    fn accept(&self, counter: p::TokenCounter, now: i64, short: u32, recalled: u32, taken: &[usize]) -> Recall {
        let formatted_block = p::tell_memories(&self.told, taken);
        let used_memories = taken
            .iter()
            .enumerate()
            .map(|(position, &i)| memory_core::recall::UsedMemoryRef {
                position: position as u32,
                ..self.references[i].clone()
            })
            .collect();
        Recall {
            now,
            short,
            recalled,
            estimated_tokens: counter.count(&formatted_block),
            formatted_block,
            used_memories,
        }
    }
}
pub(crate) async fn preview_recall(store: &StoryStore, x: ipc::MemoryRecallPreviewInputV1) -> s::Result<ipc::MemoryRecallPreviewV1> {
    let explicit = match (x.short_term_budget_tokens, x.recalled_budget_tokens) {
        (Some(a), Some(b)) => Some((a, b)),
        (None, None) if x.profile_id.is_some() => None,
        _ => return Err(s::INVALID),
    };
    let absent = x.request_id.is_none();
    let settings = store.settings.get();
    let mut spec = validate(GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        story_id: x.story_id,
        channel: x.channel,
        speaker_ids: x.speaker_ids,
        audience_ids: x.audience_ids,
        group_secret_filter: x.group_secret_filter,
        request_id: x.request_id.unwrap_or_else(|| "preview".into()),
        user_message_literal: false,
        user_message_body: x.user_message_body,
        profile_id: x.profile_id.unwrap_or_else(|| "preview".into()),
        model_override: None,
        user_actor_id: None,
        place: None,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
    })
    .map_err(|_| s::INVALID)?;
    if absent {
        spec.request_id.clear();
    }
    if explicit.is_some() {
        spec.profile_id.clear();
    }
    let remembering = remembering(&settings);
    let people = [spec.speaker_ids.clone(), spec.audience_ids.clone()];
    store
        .db
        .execute_read(move |tx| {
            memory_core::validate_viewers(tx, &people[0])?;
            if !people[1].is_empty() {
                memory_core::validate_viewers(tx, &people[1])?;
            }
            Ok(())
        })
        .await?;
    let Some((short, recalled)) = explicit else {
        let peek = Direction {
            peek: true,
            ..Default::default()
        };
        let snapshot = search(store, spec, peek).await?.snapshot;
        return Ok(snapshot.recall.into_preview(snapshot.spec.story_id));
    };
    let source = store.db.execute_read(move |tx| load(tx, spec, remembering, 1, "", None, false, false)).await?;
    tokio::task::spawn_blocking(move || {
        // Explicit budgets name no model, so these are plain Gemma tokens.
        let counter = p::TokenCounter::new("gemini", "");
        let words = source.recall_request.as_deref().unwrap_or("");
        let ranked = source.window(words, &source.raw_events)?.ranked;
        let (selected, _) = p::select_memories(counter, &ranked.told, short, recalled);
        Ok(ranked
            .accept(counter, source.now, short, recalled, &selected)
            .into_preview(source.spec.story_id))
    })
    .await
    .map_err(|_| s::INVALID)?
}
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedPromptProjection {
    pub fixed_system: String,
    pub dynamic_context: String,
    pub zone1_history: Vec<(bool, String, usize)>,
    pub zone2_messages: Vec<(bool, String, usize)>,
    pub prefix_hash: String,
    pub dynamic_tokens: u32,
}

#[cfg(test)]
pub(crate) async fn prepare_for_test(store: &StoryStore, spec: GenerateTaskSpecV1) -> s::Result<PreparedPromptProjection> {
    let p = prepare(store, spec).await?;
    let zones = &p.request.zones;
    let map_msgs = |msgs: &[p::Message]| msgs.iter().map(|m| (m.model, m.text.clone(), m.images.len())).collect();
    Ok(PreparedPromptProjection {
        fixed_system: zones.fixed_system.clone(),
        dynamic_context: zones.dynamic_context.clone(),
        zone1_history: map_msgs(&zones.zone1_history),
        zone2_messages: map_msgs(&zones.zone2_messages),
        prefix_hash: p.snapshot.diag.prefix_hash,
        dynamic_tokens: p.snapshot.diag.dynamic_tokens,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    /// The history as it was gathered before: all of it, and then the summaries put in place.
    fn everything(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, keep: Option<usize>) -> s::Result<Vec<s::EventRecord>> {
        let viewers = effective_viewers(tx, spec)?;
        let mut known = s::authorized_history(tx, &spec.story_id, &spec.channel, &viewers)?;
        known.retain(|e| !is_note(e));
        let chapters = Chapters::of(&s::story(tx, &spec.story_id)?.meta_json);
        let Some(keep) = keep.filter(|_| spec.channel == "scene") else {
            return Ok(known);
        };
        let starts = chapter_starts(&s::timeline(tx, &spec.story_id, Some("scene"), &[], u32::MAX)?.events);
        for pair in starts.windows(2) {
            let ((from, seq, title), until) = (&pair[0], pair[1].0);
            let Some((text, keep)) = chapters.summary(*seq, keep) else { continue };
            let first = known.partition_point(|e| e.seq <= *from);
            let end = known.partition_point(|e| e.seq <= until);
            if end - first <= keep {
                continue;
            }
            let last = end - keep;
            let mut told = known[last - 1].clone();
            told.at_ms = known[first].at_ms;
            told.kind = "Chapter summary".into();
            (told.actor_id, told.actor_name, told.meta_json) = (None, None, "{}".into());
            told.body = if title.is_empty() { text.into() } else { format!("{title}\n{text}") };
            known.splice(first..last, [told]);
        }
        Ok(known)
    }
    /// What is sent, and what would be sent had the whole story been read. Then how much was read.
    pub async fn both_ways(store: &StoryStore, spec: GenerateTaskSpecV1) -> [String; 2] {
        let settings = store.settings.get();
        let (keep, guidance) = (remembering(&settings), Guidance::new(settings.clone(), store));
        let whole = spec.clone();
        let mut source = store
            .db
            .execute_read(move |tx| {
                let events = everything(tx, &whole, keep)?;
                Ok(Source {
                    events,
                    cut: false,
                    ..load(tx, whole, keep, 1, "", None, false, settings.game_enabled)?
                })
            })
            .await
            .unwrap();
        let current = format!("user:{}", spec.request_id);
        source.events.retain(|e| e.uid != current);
        let whole = assemble_generation(source, guidance, Direction::default()).unwrap().unwrap();
        let short = prepare(store, spec).await.unwrap();
        [short, whole].map(|p| {
            let zones = &p.request.zones;
            let told = |messages: &[p::Message]| messages.iter().map(|m| (m.model, m.text.clone(), m.images.len())).collect::<Vec<_>>();
            let lines = (told(&zones.zone1_history), told(&zones.zone2_messages));
            let count = (p.snapshot.diag.prefix_hash, p.snapshot.diag.dynamic_tokens, p.history.tokens, p.rollover);
            format!("{}\n{}\n{lines:?}\n{count:?}", zones.fixed_system, zones.dynamic_context)
        })
    }
}
