//! What makes a story a game: its variables, scenes, endings, and the pictures and music of its
//! places, kept in the story's `meta.game`. The app decides everything here. No model is asked.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use story_core as s;
use tavern::{VariableDef, VariableKind, VariableState, VariableUpdateMode};

const MAX_BYTES: usize = 256 * 1024;
const MAX_VARIABLES: usize = 100;
const MAX_SCENES: usize = 200;
const MAX_ENDINGS: usize = 50;
const MAX_PLACES: usize = 200;
const MAX_CONDITIONS: usize = 20;
const MAX_NEXT: usize = 20;
const MAX_ID_CHARS: usize = 80;
const MAX_TITLE_CHARS: usize = 120;
const MAX_BRIEF_CHARS: usize = 4000;
const MAX_CUES: usize = 200;
const MAX_ON_STAGE: usize = 8;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryGameMeta {
    pub version: u32,
    pub variables: Vec<GameVariable>,
    pub scenes: Vec<GameScene>,
    pub endings: Vec<GameEnding>,
    pub backgrounds: BTreeMap<String, ImageRef>,
    /// Other names of a place, to the one it goes by.
    pub place_aliases: BTreeMap<String, String>,
    pub place_bgm_cues: BTreeMap<String, String>,
    pub map_pack_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameVariableKind {
    Number,
    Text,
    List,
}

/// Who a value may be told to. What is not said, or not known here, is told to nobody.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GameVisibility {
    Public,
    /// Those who were there each time it changed.
    Witnesses,
    /// Its owner alone.
    Private,
    #[default]
    System,
}
impl<'de> Deserialize<'de> for GameVisibility {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Option::<String>::deserialize(d)?.as_deref() {
            Some("public") => Self::Public,
            Some("witnesses") => Self::Witnesses,
            Some("private") => Self::Private,
            _ => Self::System,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameVariable {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: GameVariableKind,
    #[serde(default)]
    pub initial: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default)]
    pub visibility: GameVisibility,
    /// Whose a private value is. Settled when it is first defined, whoever is played later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_person_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameScene {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub place: Option<String>,
    #[serde(default)]
    pub when: Vec<Condition>,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub next: Vec<NextScene>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgm_cue: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextScene {
    pub scene_id: String,
    #[serde(default)]
    pub when: Vec<Condition>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEnding {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub when: Vec<Condition>,
    #[serde(default)]
    pub order: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionOp {
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<=")]
    AtMost,
    #[serde(rename = "==")]
    Is,
    #[serde(rename = "has")]
    Has,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub variable: String,
    pub op: ConditionOp,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRef {
    pub blob_sha256: String,
    #[serde(default)]
    pub label: String,
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).filter(|n| n.is_finite())
}
/// The things a list holds. Lists are kept as JSON text, as SillyTavern keeps them.
fn items(value: &Value) -> Option<Vec<String>> {
    let list: Vec<Value> = serde_json::from_str(value.as_str()?).ok()?;
    Some(list.iter().map(tavern::text).collect())
}

impl Condition {
    fn holds(&self, state: &VariableState) -> bool {
        let Some(now) = state.get(&self.variable) else { return false };
        let both = || number(&now).zip(number(&self.value));
        match self.op {
            ConditionOp::AtLeast => both().is_some_and(|(a, b)| a >= b),
            ConditionOp::AtMost => both().is_some_and(|(a, b)| a <= b),
            ConditionOp::Is => both().map_or_else(|| tavern::text(&now) == tavern::text(&self.value), |(a, b)| a == b),
            ConditionOp::Has => {
                let wanted = tavern::text(&self.value);
                items(&now).map_or_else(|| tavern::text(&now).contains(&wanted), |held| held.contains(&wanted))
            }
        }
    }
    fn valid(&self) -> bool {
        tavern::valid_key(&self.variable)
            && match self.op {
                ConditionOp::AtLeast | ConditionOp::AtMost => number(&self.value).is_some(),
                _ => self.value.is_number() || self.value.as_str().is_some_and(|t| t.chars().count() <= MAX_TITLE_CHARS),
            }
    }
}
fn all_hold(when: &[Condition], state: &VariableState) -> bool {
    when.iter().all(|c| c.holds(state))
}

impl GameVariable {
    /// The definition the rest of the app works with. One of a status panel keeps how it is
    /// written and described; the range and who may know are the game's.
    fn define(&self, panel: Option<&VariableDef>) -> VariableDef {
        let kind = match self.kind {
            GameVariableKind::Number => VariableKind::Number,
            _ => VariableKind::Text,
        };
        let told = self.visibility != GameVisibility::System;
        let initial = Value::String(self.initial.clone());
        VariableDef {
            key: self.key.clone(),
            kind,
            default: tavern::coerce(kind, &initial),
            min: self.min,
            max: self.max,
            ai_read: told,
            ai_write: told && panel.is_none_or(|d| d.ai_write),
            description: panel.map(|d| d.description.clone()).unwrap_or_default(),
            max_step: panel.and_then(|d| d.max_step),
            update_mode: panel.map_or(VariableUpdateMode::Native, |d| d.update_mode),
        }
    }
    fn valid(&self) -> bool {
        tavern::valid_key(&self.key)
            && self.initial.len() <= MAX_BRIEF_CHARS
            && self.min.is_none_or(f64::is_finite)
            && self.max.is_none_or(f64::is_finite)
            && self.min.zip(self.max).is_none_or(|(lo, hi)| lo <= hi)
    }
}

fn id(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_ID_CHARS && !text.contains(char::is_control)
}
fn title(text: &str) -> bool {
    text.chars().count() <= MAX_TITLE_CHARS && !text.contains(char::is_control)
}
fn conditions(when: &[Condition]) -> bool {
    when.len() <= MAX_CONDITIONS && when.iter().all(Condition::valid)
}
fn unique<'a>(ids: impl Iterator<Item = &'a String>) -> bool {
    let mut seen = HashSet::new();
    ids.into_iter().all(|id| seen.insert(id))
}
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl StoryGameMeta {
    /// The setting of a story, or none when it has none or what is there makes no sense.
    pub fn of(meta_json: &str) -> Option<Self> {
        let mut meta: Value = serde_json::from_str(meta_json).ok()?;
        validate(&meta.get_mut("game").filter(|v| !v.is_null())?.take()).ok()
    }
    pub fn canonical(&self, place: &str) -> String {
        let place = place.trim();
        self.place_aliases.get(place).map_or(place, String::as_str).to_owned()
    }
    pub fn variable(&self, key: &str) -> Option<&GameVariable> {
        self.variables.iter().find(|v| v.key == key)
    }
    pub fn define(&self, state: &mut VariableState) {
        for var in &self.variables {
            let def = var.define(state.defs.get(&var.key));
            state.defs.insert(var.key.clone(), def);
        }
    }
    pub fn scene(&self, id: &str) -> Option<&GameScene> {
        self.scenes.iter().find(|scene| scene.id == id)
    }
    fn is_at(&self, scene: &GameScene, place: Option<&str>) -> bool {
        let wanted = scene.place.as_deref();
        wanted.is_none_or(|wanted| place.is_some_and(|now| self.canonical(wanted) == now))
    }
    /// The scene after `before`, always the same for the same values and place: the first way out
    /// that is open, the same scene while it may go on here, or the first one that may begin.
    pub fn next_scene(&self, before: Option<&str>, state: &VariableState, place: Option<&str>) -> Option<&GameScene> {
        let before = before.and_then(|id| self.scene(id));
        let onward = before
            .and_then(|scene| scene.next.iter().find(|n| all_hold(&n.when, state)))
            .and_then(|n| self.scene(&n.scene_id));
        onward
            .or(before.filter(|scene| self.is_at(scene, place)))
            .or_else(|| self.scenes.iter().find(|scene| self.is_at(scene, place) && all_hold(&scene.when, state)))
    }
}

/// Where a game has come to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub place: Option<String>,
    pub scene: Option<String>,
    /// Since when the place and the scene are what they are.
    pub since: i64,
    /// Endings in the order they were reached, and the entry that reached each. They are read out
    /// of the story, so every branch and every try has its own.
    pub endings: Vec<(String, i64)>,
}
impl StoryGameMeta {
    /// The ending that holds now. One without conditions is not finished yet, and never does.
    fn ending(&self, state: &VariableState) -> Option<&GameEnding> {
        let open = self.endings.iter().filter(|e| !e.when.is_empty() && all_hold(&e.when, state));
        open.min_by_key(|e| e.order)
    }
    /// Goes through the story up to an entry. `preview` is a place looked at and not gone to yet.
    pub fn progress(&self, tx: &s::StoryTransaction<'_>, story: &str, upto: i64, preview: Option<&str>, endings: bool) -> s::Result<Progress> {
        let places = s::places_upto(tx, story, upto)?;
        // Without scenes only a change of place begins something new.
        let seqs: Vec<i64> = if self.scenes.is_empty() && !(endings && !self.endings.is_empty()) {
            places.iter().map(|(seq, _)| *seq).collect()
        } else {
            let lived = |e: &s::Skimmed| e.seq <= upto && e.channel == "scene" && !s::BOOKKEEPING.contains(&e.kind.as_str());
            s::skim(tx, story, s::Look::Nothing)?.iter().filter(|e| lived(e)).map(|e| e.seq).collect()
        };
        let truth = crate::variables::compute(tx, story, &crate::variables::panels(tx, story)?, Some(upto), None)?;
        let mut state = VariableState::default();
        state.defs.clone_from(&truth.state.defs);
        let mut steps = truth.steps.into_iter().peekable();
        let mut places = places.into_iter().peekable();
        let mut now = Progress::default();
        for seq in seqs {
            while let Some(step) = steps.next_if(|step| step.seq <= seq) {
                state.values.insert(step.change.key, step.change.to);
            }
            let mut place = now.place.clone();
            while let Some((_, said)) = places.next_if(|(at, _)| *at <= seq) {
                place = Some(self.canonical(&said));
            }
            let scene = self.next_scene(now.scene.as_deref(), &state, place.as_deref()).map(|s| s.id.clone());
            if (&place, &scene) != (&now.place, &now.scene) {
                (now.place, now.scene, now.since) = (place, scene, seq);
            }
            if let Some(ending) = self.ending(&state).filter(|e| endings && !now.endings.iter().any(|(id, _)| *id == e.id)) {
                now.endings.push((ending.id.clone(), seq));
            }
        }
        if let Some(place) = preview.map(|p| self.canonical(p)).filter(|p| now.place.as_ref() != Some(p)) {
            now.scene = self.next_scene(now.scene.as_deref(), &truth.state, Some(&place)).map(|s| s.id.clone());
            (now.place, now.since) = (Some(place), i64::MAX);
        }
        Ok(now)
    }
}

/// How one try of an entry is staged. It holds for the very words it was made for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageDirection {
    pub version: u32,
    pub text_hash: String,
    pub swipe: u32,
    pub cues: Vec<StageCue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageCue {
    pub text_offset: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ImageRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cg: Option<ImageRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub characters: Option<Vec<StageCharacter>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<StageTransition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgm_cue: Option<String>,
    /// Set by hand, so staging the entry again leaves it alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageTransition {
    Cut,
    Fade,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageCharacter {
    pub person_id: String,
    pub name: String,
    pub expression: String,
    pub position: StagePosition,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagePosition {
    Left,
    Center,
    Right,
}

impl StageDirection {
    pub fn parse(value: Value) -> s::Result<Self> {
        let stage: Self = serde_json::from_value(value).map_err(|_| s::INVALID)?;
        let image = |i: &ImageRef| is_sha256(&i.blob_sha256) && title(&i.label);
        let valid = stage.version == 1
            && is_sha256(&stage.text_hash)
            && stage.cues.len() <= MAX_CUES
            && stage.cues.windows(2).all(|pair| pair[0].text_offset <= pair[1].text_offset)
            && stage.cues.iter().all(|cue| {
                cue.background.iter().chain(&cue.cg).all(image)
                    && cue.bgm_cue.as_deref().is_none_or(crate::story_bgm::is_cue_label)
                    && cue
                        .characters
                        .as_ref()
                        .is_none_or(|all| all.len() <= MAX_ON_STAGE && all.iter().all(|c| id(&c.person_id) && title(&c.name) && title(&c.expression)))
            });
        valid.then_some(stage).ok_or(s::INVALID)
    }
    /// What an event holds for the words it says now.
    pub fn of(e: &s::EventRecord, swipe: u32) -> Option<Self> {
        let mut meta: Value = serde_json::from_str(&e.meta_json).ok()?;
        let stage = Self::parse(meta.get_mut("stage")?.take()).ok()?;
        (stage.swipe == swipe && stage.text_hash == crate::script_runtime::body_sha256(&e.body)).then_some(stage)
    }
    /// The music asked for at a place in the text.
    pub fn bgm_at(&self, offset: u32) -> Option<&str> {
        self.cues
            .iter()
            .take_while(|cue| cue.text_offset <= offset)
            .filter_map(|cue| cue.bgm_cue.as_deref())
            .last()
    }
    fn pictures(&self) -> impl Iterator<Item = &ImageRef> {
        self.cues.iter().flat_map(|cue| cue.background.iter().chain(&cue.cg))
    }
}

pub const STAGE_STALE: s::StoryCoreError = s::StoryCoreError::Domain("STAGE_STALE");

/// Stages one try of an entry, or takes its staging away. Nothing is staged for words that are no
/// longer there. The story, its memories, and what is being written stay as they are.
pub fn set_stage(
    tx: &s::StoryTransaction<'_>,
    hook: &dyn s::EventMutationHook,
    story: &str,
    seq: i64,
    swipe: u32,
    text_hash: &str,
    stage: Option<Value>,
) -> s::Result<s::EventRecord> {
    let e = s::authorize_event_access(tx, story, seq)?;
    s::guard_bookkeeping_mutation(&e)?;
    let tries = s::list_swipes(tx, story, seq)?;
    let shown = tries.iter().find(|t| t.swipe_index == swipe).ok_or(STAGE_STALE)?;
    if crate::script_runtime::body_sha256(&shown.body) != text_hash {
        return Err(STAGE_STALE);
    }
    let stage = stage.map(StageDirection::parse).transpose()?;
    if let Some(stage) = &stage {
        if stage.swipe != swipe || stage.text_hash != text_hash {
            return Err(STAGE_STALE);
        }
        for image in stage.pictures() {
            s::authorize_blob_read(tx, &image.blob_sha256, Some(story), Some(&e.channel), None)?;
        }
    }
    let mut meta: serde_json::Map<String, Value> = serde_json::from_str(&e.meta_json).map_err(|_| s::INVALID)?;
    let stage = stage.map(|stage| serde_json::to_value(stage).map_err(|_| s::INVALID)).transpose()?;
    if shown.is_active {
        match stage {
            Some(stage) => meta.insert("stage".into(), stage),
            None => meta.remove("stage"),
        };
    } else {
        let mut others = match meta.remove("otherStages") {
            Some(Value::Object(others)) => others,
            _ => serde_json::Map::new(),
        };
        match stage {
            Some(stage) => others.insert(swipe.to_string(), stage),
            None => others.remove(&swipe.to_string()),
        };
        if !others.is_empty() {
            meta.insert("otherStages".into(), others.into());
        }
    }
    let next = Value::Object(meta).to_string();
    if next == e.meta_json {
        return Ok(e);
    }
    s::mutate_event(tx, hook, story, seq, s::EventMutation::EditMeta(next))
}

pub fn validate(value: &Value) -> s::Result<StoryGameMeta> {
    if value.to_string().len() > MAX_BYTES {
        return Err(s::INVALID);
    }
    let game: StoryGameMeta = serde_json::from_value(value.clone()).map_err(|_| s::INVALID)?;
    let places = [game.backgrounds.len(), game.place_aliases.len(), game.place_bgm_cues.len()];
    let cue = |label: &String| crate::story_bgm::is_cue_label(label);
    let valid = game.version == 1
        && game.variables.len() <= MAX_VARIABLES
        && game.scenes.len() <= MAX_SCENES
        && game.endings.len() <= MAX_ENDINGS
        && places.iter().all(|n| *n <= MAX_PLACES)
        && unique(game.variables.iter().map(|v| &v.key))
        && unique(game.scenes.iter().map(|v| &v.id))
        && unique(game.endings.iter().map(|v| &v.id))
        && game.variables.iter().all(GameVariable::valid)
        && game.scenes.iter().all(|scene| {
            id(&scene.id)
                && title(&scene.title)
                && scene.place.as_deref().is_none_or(s::valid_place)
                && scene.brief.chars().count() <= MAX_BRIEF_CHARS
                && conditions(&scene.when)
                && scene.next.len() <= MAX_NEXT
                && scene.next.iter().all(|n| id(&n.scene_id) && conditions(&n.when))
                && scene.bgm_cue.as_ref().is_none_or(cue)
        })
        && game.endings.iter().all(|e| id(&e.id) && title(&e.title) && conditions(&e.when))
        && game
            .backgrounds
            .iter()
            .all(|(place, image)| s::valid_place(place) && is_sha256(&image.blob_sha256) && title(&image.label))
        && game.place_aliases.iter().all(|(a, b)| s::valid_place(a) && s::valid_place(b))
        && game.place_bgm_cues.iter().all(|(place, label)| s::valid_place(place) && cue(label))
        && game.map_pack_id.as_deref().is_none_or(id);
    valid.then_some(game).ok_or(s::INVALID)
}

/// Checks a changed `game`, and settles whose its private values are while someone is played.
/// A setting that stays as it was is left alone.
pub fn settle_change(before: Option<&str>, persona: Option<&str>, meta_json: &mut Option<String>, meta_patch: &mut Option<String>) -> s::Result<()> {
    let game_of = |json: &str| serde_json::from_str::<Value>(json).ok().and_then(|v| v.get("game").cloned());
    let slot = if meta_patch.as_deref().and_then(game_of).is_some() {
        meta_patch
    } else {
        meta_json
    };
    let Some(text) = slot else { return Ok(()) };
    let mut whole: Value = serde_json::from_str(text).map_err(|_| s::INVALID)?;
    let Some(game) = whole.get_mut("game").filter(|g| !g.is_null()) else {
        return Ok(());
    };
    if before.and_then(game_of).as_ref() == Some(game) {
        return Ok(());
    }
    validate(game)?;
    if let Some(persona) = persona {
        for var in game["variables"].as_array_mut().into_iter().flatten() {
            if var["visibility"] == "private" && var["ownerPersonId"].as_str().is_none_or(str::is_empty) {
                var["ownerPersonId"] = persona.into();
            }
        }
    }
    *text = whole.to_string();
    Ok(())
}

pub struct Gift {
    pub story: String,
    pub action: String,
    pub key: String,
    pub item: String,
    pub recipient: String,
    pub audience: Vec<String>,
    pub body: String,
    pub place: Option<String>,
}

/// Takes one thing out of a bag and tells it as one event. The same action never happens twice in
/// one line of the story, while a branch from before it may still do it.
pub fn give(tx: &s::StoryTransaction<'_>, gift: &Gift) -> s::Result<(s::EventRecord, bool)> {
    if let Some(done) = s::game_action(tx, &gift.story, &gift.action)? {
        return Ok((done, true));
    }
    let story = s::story(tx, &gift.story)?;
    let persona = story.persona_id.ok_or(s::INVALID)?;
    let game = StoryGameMeta::of(&story.meta_json).ok_or(s::INVALID)?;
    let there = |id: &String| gift.audience.contains(id);
    if game.variable(&gift.key).is_none_or(|v| v.kind != GameVariableKind::List)
        || !there(&persona)
        || !there(&gift.recipient)
        || gift.recipient == persona
        || gift.place.as_deref().is_some_and(|p| !s::valid_place(p))
        || !tavern::variable_changes(&gift.body).is_empty()
    {
        return Err(s::INVALID);
    }
    let truth = crate::variables::compute(tx, &gift.story, &crate::variables::panels(tx, &gift.story)?, None, None)?;
    let mut held = truth.state.get(&gift.key).as_ref().and_then(items).unwrap_or_default();
    let at = held.iter().position(|x| *x == gift.item).ok_or(s::StoryCoreError::Domain("ITEM_NOT_HELD"))?;
    held.remove(at);
    let left = serde_json::json!({"set": {(gift.key.clone()): serde_json::json!(held).to_string()}});
    // A closing tag inside a name would end the block early.
    let change = left.to_string().replace("</", "<\\/");
    let meta = serde_json::json!({"gameAction": {
        "logicalActionId": gift.action, "kind": "gift", "itemKey": gift.key, "item": gift.item, "qty": 1, "recipientId": gift.recipient,
    }});
    let event = s::append_event(
        tx,
        s::AppendEventInput {
            story_id: gift.story.clone(),
            uid: None,
            channel: "scene".into(),
            kind: "user".into(),
            actor_id: Some(persona),
            place: gift.place.clone(),
            body: format!("{} <updateVar>{change}</updateVar>", gift.body.trim()),
            audience_ids: gift.audience.clone(),
            at_ms: None,
            meta_json: Some(meta.to_string()),
        },
    )?;
    Ok((event, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sha() -> String {
        "a".repeat(64)
    }
    fn full() -> Value {
        json!({
            "version": 1,
            "variables": [
                {"key": "호감도", "type": "number", "initial": "10", "min": 0, "max": 100, "show": "relation", "visibility": "witnesses"},
                {"key": "소지품", "type": "list", "initial": "[\"열쇠\"]", "show": "bag", "visibility": "private"},
            ],
            "scenes": [
                {"id": "a", "title": "만남", "when": [], "next": [{"sceneId": "c", "when": [{"variable": "호감도", "op": ">=", "value": 50}]}]},
                {"id": "b", "title": "카페", "place": "카페", "when": [{"variable": "소지품", "op": "has", "value": "열쇠"}]},
                {"id": "c", "title": "고백", "bgmCue": "rain"},
            ],
            "endings": [{"id": "e", "title": "끝", "when": [], "order": 1}],
            "backgrounds": {"카페": {"blobSha256": sha(), "label": "낮"}},
            "placeAliases": {"그 카페": "카페"},
            "placeBgmCues": {"카페": "rain"},
            "mapPackId": null,
            "later": {"unknown": true},
        })
    }
    fn state(game: &StoryGameMeta) -> VariableState {
        let mut state = VariableState::default();
        game.define(&mut state);
        state
    }

    #[test]
    fn settings_are_checked_and_what_is_not_known_is_told_to_nobody() {
        let game = validate(&full()).unwrap();
        assert_eq!(game.canonical(" 그 카페 "), "카페");
        let mut odd = full();
        odd["variables"][0]["visibility"] = json!("everyone");
        assert_eq!(validate(&odd).unwrap().variables[0].visibility, GameVisibility::System);
        odd["variables"][0].as_object_mut().unwrap().remove("visibility");
        assert_eq!(validate(&odd).unwrap().variables[0].visibility, GameVisibility::System);
        for (path, bad) in [
            ("/version", json!(2)),
            ("/variables/0/key", json!("a::b")),
            ("/variables/1/key", json!("호감도")),
            ("/variables/0/min", json!(200)),
            ("/scenes/1/id", json!("a")),
            ("/scenes/0/next/0/when/0/op", json!(">")),
            ("/scenes/0/next/0/when/0/value", json!("많이")),
            ("/scenes/2/bgmCue", json!("C:/music/rain.mp3")),
            ("/scenes/2/bgmCue", json!("off")),
            ("/placeBgmCues/카페", json!("../x")),
            ("/backgrounds/카페/blobSha256", json!("https://example.com/a.png")),
        ] {
            let mut broken = full();
            *broken.pointer_mut(path).unwrap() = bad;
            assert!(validate(&broken).is_err(), "{path}");
        }
    }

    #[test]
    fn scenes_follow_the_first_open_way_and_then_the_first_that_fits() {
        let game = validate(&full()).unwrap();
        let mut now = state(&game);
        let id = |s: Option<&GameScene>| s.map(|s| s.id.clone());
        assert_eq!(id(game.next_scene(None, &now, Some("카페"))).as_deref(), Some("a"));
        now.apply(&tavern::Change::set("호감도", json!(50)), true);
        assert_eq!(id(game.next_scene(Some("a"), &now, None)).as_deref(), Some("c"));
        let mut places = game.clone();
        places.scenes.remove(0);
        assert_eq!(id(places.next_scene(None, &now, Some("카페"))).as_deref(), Some("b"));
        assert_eq!(id(places.next_scene(None, &now, Some("바다"))).as_deref(), Some("c"));
        // A scene goes on while nothing leads out of it, for as long as the story stays there.
        assert_eq!(id(game.next_scene(Some("c"), &now, None)).as_deref(), Some("c"));
        assert_eq!(id(places.next_scene(Some("b"), &now, Some("카페"))).as_deref(), Some("b"));
        assert_eq!(id(places.next_scene(Some("b"), &now, Some("바다"))).as_deref(), Some("c"));
        now.apply(&tavern::Change::set("소지품", json!("[]")), true);
        assert_eq!(id(places.next_scene(None, &now, Some("카페"))).as_deref(), Some("c"));
    }

    #[test]
    fn a_private_value_belongs_to_who_was_played_when_it_was_defined() {
        let mut patch = Some(json!({"game": full(), "memo": "m"}).to_string());
        settle_change(None, Some("me"), &mut None, &mut patch).unwrap();
        let first = patch.clone().unwrap();
        assert_eq!(StoryGameMeta::of(&first).unwrap().variables[1].owner_person_id.as_deref(), Some("me"));
        assert!(first.contains("unknown") && first.contains("memo"));
        settle_change(Some(&first), Some("other"), &mut None, &mut patch).unwrap();
        assert_eq!(patch.as_deref(), Some(first.as_str()));
        let mut broken = Some(json!({"game": {"version": 9}}).to_string());
        assert!(settle_change(None, None, &mut broken, &mut None).is_err());
        assert!(settle_change(broken.clone().as_deref(), None, &mut broken, &mut None).is_ok());
        assert!(settle_change(None, None, &mut None, &mut Some(r#"{"game":null}"#.into())).is_ok());
    }
}
