//! The music of a story: what `meta.bgm` may hold, what the model is told about it, and what plays now.

use crate::game::StoryGameMeta;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use story_core::{self as s, StoryTransaction as Tx};

const MAX_BYTES: usize = 16 * 1024;
const MAX_CUES: usize = 32;
const MAX_MOOD_CHARS: usize = 160;
const MAX_TITLE_CHARS: usize = 120;
const MAX_FILE_CHARS: usize = 160;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoryBgmConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub auto_switch: bool,
    #[serde(default)]
    pub default_track_id: Option<String>,
    #[serde(default)]
    pub default_playlist_id: Option<String>,
    #[serde(default)]
    pub default_fallback: Option<StoryBgmFallback>,
    #[serde(default)]
    pub cues: Vec<StoryBgmCue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoryBgmCue {
    pub label: String,
    #[serde(default)]
    pub mood: String,
    #[serde(default)]
    pub track_id: Option<String>,
    #[serde(default)]
    pub fallback: Option<StoryBgmFallback>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum StoryBgmFallback {
    Youtube {
        video_id: String,
        #[serde(default)]
        start_seconds: Option<u32>,
        title: String,
    },
    Local {
        file_name: String,
        title: String,
    },
}

impl StoryBgmConfig {
    fn cue(&self, label: &str) -> Option<&StoryBgmCue> {
        let wanted = tavern::normalize_bgm_label(label)?;
        self.cues
            .iter()
            .find(|c| tavern::normalize_bgm_label(&c.label).as_deref() == Some(wanted.as_str()))
    }
    fn default_music(&self) -> ResolvedBgm {
        if self.default_track_id.is_none() && self.default_playlist_id.is_none() && self.default_fallback.is_none() {
            return ResolvedBgm::None;
        }
        ResolvedBgm::Default {
            track_id: self.default_track_id.clone(),
            playlist_id: self.default_playlist_id.clone(),
            fallback: self.default_fallback.clone(),
        }
    }
    fn switches(&self) -> bool {
        self.enabled && self.auto_switch
    }
}

fn uuid_v4(id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok_and(|u| u.get_version_num() == 4 && u.hyphenated().to_string() == id)
}

/// Words that point at a place on some device, which must never travel with a story.
fn names_a_path(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let drive = bytes
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'\\' | b'/'));
    drive
        || ["\\\\", "/users/", "/home/", "/storage/", "file://", "content://"]
            .iter()
            .any(|p| lower.contains(p))
}

fn plain(text: &str, chars: std::ops::RangeInclusive<usize>) -> bool {
    chars.contains(&text.chars().count()) && !text.contains(char::is_control) && !names_a_path(text)
}

/// A name for music as the story uses it. Never an id, an address, or a file.
pub fn is_cue_label(label: &str) -> bool {
    !names_a_path(label) && tavern::normalize_bgm_label(label).is_some_and(|label| !tavern::is_stop_label(&label))
}

fn title(text: &str) -> bool {
    !text.trim().is_empty() && plain(text, 1..=MAX_TITLE_CHARS)
}

fn file_name(name: &str) -> bool {
    (1..=MAX_FILE_CHARS).contains(&name.chars().count())
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.contains(char::is_control)
        && !matches!(name, "." | "..")
        && !name.ends_with([' ', '.'])
}

fn fallback(f: &StoryBgmFallback) -> bool {
    match f {
        StoryBgmFallback::Youtube {
            video_id,
            start_seconds,
            title: name,
        } => crate::music::valid_video(video_id, *start_seconds) && title(name),
        StoryBgmFallback::Local { file_name: name, title: shown } => file_name(name) && title(shown),
    }
}

pub fn validate_story_bgm(value: &Value) -> s::Result<StoryBgmConfig> {
    if serde_json::to_vec(value).map_err(|_| s::INVALID)?.len() > MAX_BYTES {
        return Err(s::INVALID);
    }
    let config: StoryBgmConfig = serde_json::from_value(value.clone()).map_err(|_| s::INVALID)?;
    let ids = [&config.default_track_id, &config.default_playlist_id];
    let mut labels = std::collections::HashSet::new();
    let valid = ids.iter().all(|id| id.as_deref().is_none_or(uuid_v4))
        && !ids.iter().all(|id| id.is_some())
        && config.default_fallback.as_ref().is_none_or(fallback)
        && config.cues.len() <= MAX_CUES
        && config.cues.iter().all(|cue| {
            tavern::normalize_bgm_label(&cue.label).is_some_and(|label| !tavern::is_stop_label(&label) && labels.insert(label))
                && plain(&cue.mood, 0..=MAX_MOOD_CHARS)
                && cue.track_id.as_deref().is_none_or(uuid_v4)
                && cue.fallback.as_ref().is_none_or(fallback)
        });
    valid.then_some(config).ok_or(s::INVALID)
}

/// What `meta.bgm` holds. `None` when there is none, an error when it is not valid.
fn config_of(meta_json: &str) -> Option<s::Result<StoryBgmConfig>> {
    let meta: Value = serde_json::from_str(meta_json).ok()?;
    let bgm = meta.get("bgm").filter(|v| !v.is_null())?;
    Some(validate_story_bgm(bgm))
}

/// Checks `bgm` when a change sets it to something new. One that stays as it was is left alone,
/// however it looks, so older stories can still be edited.
pub fn check_bgm_change(before_meta: Option<&str>, meta_json: Option<&str>, meta_patch: Option<&str>) -> s::Result<()> {
    let bgm_of = |json: &str| match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(mut fields)) => fields.remove("bgm"),
        _ => None,
    };
    let next = meta_patch.and_then(bgm_of).or_else(|| meta_json.and_then(bgm_of));
    let before = before_meta.and_then(bgm_of);
    match next {
        Some(bgm) if !bgm.is_null() && Some(&bgm) != before.as_ref() => validate_story_bgm(&bgm).map(drop),
        _ => Ok(()),
    }
}

/// One `label: mood` per scene with music, as the model reads them.
pub fn bgm_prompt_lines(config: &StoryBgmConfig) -> Vec<String> {
    config
        .cues
        .iter()
        .filter_map(|cue| {
            let label = tavern::normalize_bgm_label(&cue.label)?;
            let mood = cue.mood.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(if mood.is_empty() {
                format!("- {label}")
            } else {
                format!("- {label}: {mood}")
            })
        })
        .collect()
}

/// The instruction the model gets about music, or nothing when it gets none.
pub fn bgm_prompt(effective_bgm_prompt: &str, story_meta_json: &str, channel: &str, out_of_story: bool) -> Option<String> {
    if channel != "scene" || out_of_story || effective_bgm_prompt.trim().is_empty() {
        return None;
    }
    let config = config_of(story_meta_json)?.ok().filter(StoryBgmConfig::switches)?;
    let lines = bgm_prompt_lines(&config);
    (!lines.is_empty()).then(|| effective_bgm_prompt.replace("{{bgm}}", &lines.join("\n")))
}

pub fn fingerprint(told: &str) -> String {
    format!("{:x}", Sha256::digest(told.as_bytes()))
}

/// Changes whenever what the model is told about music would change.
pub fn bgm_prompt_fingerprint(effective_bgm_prompt: &str, story_meta_json: &str, channel: &str, out_of_story: bool) -> Option<String> {
    bgm_prompt(effective_bgm_prompt, story_meta_json, channel, out_of_story).map(|told| fingerprint(&told))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedBgm {
    Disabled,
    None,
    Stop,
    Default {
        track_id: Option<String>,
        playlist_id: Option<String>,
        fallback: Option<StoryBgmFallback>,
    },
    Cue(StoryBgmCue),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveBgm {
    pub resolved: ResolvedBgm,
    /// `meta.bgm` is there but not valid, so nothing plays.
    pub invalid: bool,
    /// The newest reply of the scene that can be seen, as `(uid, rev)`.
    pub last_scene: Option<(String, i64)>,
    pub visibility_epoch: i64,
    pub restore_generation: i64,
    /// Changes when the story asks for other music. A pick of the person holds until then.
    pub context: String,
    /// Whether the place in the text that was asked about is still there.
    pub anchor_matched: bool,
}

/// Where someone reads, as the app remembers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    pub event_uid: String,
    pub seq: i64,
    pub active_swipe: u32,
    pub text_hash: String,
    pub text_offset: u32,
}

/// What should play in a story now. The newest `<bgm>` of the scene wins, with the same answer
/// however much of the story is on screen.
pub fn resolve_active_bgm(tx: &Tx<'_>, story_id: &str, fence: s::VisibilityFence) -> s::Result<ActiveBgm> {
    fence.check(tx)?;
    let story = s::story(tx, story_id)?;
    let sight = s::authorize_visibility_scope(tx, story_id, Some("scene"), None)?;
    let (config, invalid) = match config_of(&story.meta_json) {
        None => (None, false),
        Some(Ok(config)) => (Some(config).filter(|c| c.enabled), false),
        Some(Err(_)) => (None, true),
    };
    let scanning = config.as_ref().filter(|c| c.auto_switch);
    let mut last_scene = None;
    let mut found = None;
    s::walk(tx, story_id, Some("scene"), &sight.viewers, (1, i64::MAX), true, |e| {
        if !sight.sees(&e) || e.kind != "assistant" || s::literal_draft(&e.meta_json) {
            return Ok(true);
        }
        last_scene.get_or_insert_with(|| (e.uid.clone(), e.rev));
        let Some(config) = scanning else { return Ok(false) };
        for directive in tavern::bgm_directives(&e.body).into_iter().rev() {
            found = match directive {
                tavern::BgmDirective::Stop => Some(ResolvedBgm::Stop),
                tavern::BgmDirective::Play(label) => config.cue(&label).cloned().map(ResolvedBgm::Cue),
            };
            if found.is_some() {
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    let resolved = match (&config, found) {
        (None, _) => ResolvedBgm::Disabled,
        (Some(_), Some(found)) => found,
        (Some(config), None) => config.default_music(),
    };
    Ok(ActiveBgm {
        context: fingerprint(&serde_json::json!(last_scene).to_string()),
        anchor_matched: true,
        resolved,
        invalid,
        last_scene,
        visibility_epoch: s::current_visibility_epoch(tx)?,
        restore_generation: s::current_restore_generation(tx)?,
    })
}

/// Where the reader is: the entry, how far into it, and whether that is where they left off.
fn stand(tx: &Tx<'_>, story: &str, anchor: Option<&Anchor>) -> s::Result<(Option<s::EventRecord>, u32, bool)> {
    let latest = |upto: i64| {
        let mut found = None;
        s::walk(tx, story, Some("scene"), &[], (1, upto), true, |e| {
            found = (!s::BOOKKEEPING.contains(&e.kind.as_str())).then_some(e);
            Ok(found.is_none())
        })?;
        s::Result::Ok(found)
    };
    let Some(anchor) = anchor else {
        return Ok((latest(i64::MAX)?, u32::MAX, true));
    };
    let Some(e) = s::scene_event(tx, story, &anchor.event_uid)? else {
        let before = latest(anchor.seq)?;
        let near = if before.is_some() { before } else { latest(i64::MAX)? };
        return Ok((near, 0, false));
    };
    let same = crate::script_runtime::active_swipe(tx, &e)? == anchor.active_swipe && crate::script_runtime::body_sha256(&e.body) == anchor.text_hash;
    let matched = same && e.seq == anchor.seq;
    Ok((Some(e), if same { anchor.text_offset } else { 0 }, matched))
}

/// The place and the scene of the game, and since when both have been what they are.
struct Setting {
    place: Option<String>,
    scene: Option<String>,
    since: i64,
}
fn setting(tx: &Tx<'_>, story: &str, game: &StoryGameMeta, upto: i64, preview: Option<&str>) -> s::Result<Setting> {
    let places = s::places_upto(tx, story, upto)?;
    // Without scenes only a change of place begins something new.
    let seqs: Vec<i64> = if game.scenes.is_empty() {
        places.iter().map(|(seq, _)| *seq).collect()
    } else {
        let lived = |e: &s::Skimmed| e.seq <= upto && e.channel == "scene" && !s::BOOKKEEPING.contains(&e.kind.as_str());
        s::skim(tx, story, s::Look::Nothing)?.iter().filter(|e| lived(e)).map(|e| e.seq).collect()
    };
    let truth = crate::variables::compute(tx, story, &crate::variables::panels(tx, story)?, Some(upto), None)?;
    let mut state = tavern::VariableState::default();
    state.defs.clone_from(&truth.state.defs);
    let mut steps = truth.steps.into_iter().peekable();
    let mut places = places.into_iter().peekable();
    let mut now = Setting {
        place: None,
        scene: None,
        since: 0,
    };
    for seq in seqs {
        while let Some(step) = steps.next_if(|step| step.seq <= seq) {
            state.values.insert(step.change.key, step.change.to);
        }
        let mut place = now.place.clone();
        while let Some((_, said)) = places.next_if(|(at, _)| *at <= seq) {
            place = Some(game.canonical(&said));
        }
        let scene = game.next_scene(now.scene.as_deref(), &state, place.as_deref()).map(|s| s.id.clone());
        if (&place, &scene) != (&now.place, &now.scene) {
            now = Setting { place, scene, since: seq };
        }
    }
    if let Some(place) = preview.map(|p| game.canonical(p)).filter(|p| now.place.as_ref() != Some(p)) {
        let scene = game.next_scene(now.scene.as_deref(), &truth.state, Some(&place)).map(|s| s.id.clone());
        now = Setting {
            place: Some(place),
            scene,
            since: i64::MAX,
        };
    }
    Ok(now)
}

/// What plays where someone is in the game: what the story asked for since this scene or place
/// began, then the staging of the words on screen, the scene, the place, and the story's own music.
pub fn resolve_game_bgm(tx: &Tx<'_>, story_id: &str, fence: s::VisibilityFence, anchor: Option<&Anchor>, preview: Option<&str>) -> s::Result<ActiveBgm> {
    let plain = resolve_active_bgm(tx, story_id, fence)?;
    if plain.resolved == ResolvedBgm::Disabled {
        return Ok(plain);
    }
    let meta = s::story(tx, story_id)?.meta_json;
    let config = config_of(&meta).ok_or(s::INVALID)??;
    let game = StoryGameMeta::of(&meta).unwrap_or_default();
    let (at, offset, anchor_matched) = stand(tx, story_id, anchor)?;
    let upto = at.as_ref().map_or(0, |e| e.seq);
    let now = setting(tx, story_id, &game, upto, preview)?;
    let mut asked = None;
    if config.auto_switch && now.since <= upto {
        s::walk(tx, story_id, Some("scene"), &[], (now.since, upto), true, |e| {
            if e.kind == "assistant" && !s::literal_draft(&e.meta_json) {
                asked = tavern::bgm_directives(&e.body)
                    .into_iter()
                    .rev()
                    .find_map(|directive| match directive {
                        tavern::BgmDirective::Stop => Some(ResolvedBgm::Stop),
                        tavern::BgmDirective::Play(label) => config.cue(&label).cloned().map(ResolvedBgm::Cue),
                    })
                    .map(|found| (e.uid, found));
            }
            Ok(asked.is_none())
        })?;
    }
    let staged = at
        .as_ref()
        .filter(|_| now.since <= upto)
        .map(|e| Ok::<_, s::StoryCoreError>(crate::game::StageDirection::of(e, crate::script_runtime::active_swipe(tx, e)?)))
        .transpose()?
        .flatten()
        .and_then(|stage| stage.bgm_at(offset).map(str::to_owned));
    let of_scene = now.scene.as_deref().and_then(|id| game.scene(id)).and_then(|scene| scene.bgm_cue.as_deref());
    let of_place = now.place.as_ref().and_then(|place| game.place_bgm_cues.get(place)).map(String::as_str);
    let context = serde_json::json!([
        asked.as_ref().map(|(uid, found)| (
            uid,
            matches!(found, ResolvedBgm::Stop),
            match found {
                ResolvedBgm::Cue(cue) => Some(&cue.label),
                _ => None,
            }
        )),
        now.place,
        now.scene,
        staged,
    ]);
    let cue = |label: &str| config.cue(label).cloned().map(ResolvedBgm::Cue);
    let resolved = asked
        .map(|(_, found)| found)
        .or_else(|| [staged.as_deref(), of_scene, of_place].into_iter().flatten().find_map(cue))
        .unwrap_or_else(|| config.default_music());
    Ok(ActiveBgm {
        resolved,
        context: fingerprint(&context.to_string()),
        anchor_matched,
        ..plain
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TRACK: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    const LIST: &str = "6f1c2d3e-4b5a-4c6d-8e7f-9a0b1c2d3e4f";

    fn valid() -> Value {
        json!({
            "enabled": true,
            "autoSwitch": true,
            "defaultTrackId": TRACK,
            "defaultFallback": {"kind": "youtube", "videoId": "dQw4w9WgXcQ", "startSeconds": 30, "title": "Theme"},
            "cues": [
                {"label": "Rainy Night", "mood": "quiet, sad rain", "trackId": TRACK},
                {"label": "비 오는 밤", "mood": "", "fallback": {"kind": "local", "fileName": "rain.mp3", "title": "Rain"}},
            ]
        })
    }

    fn with(path: &str, value: Value) -> Value {
        let mut v = valid();
        let mut at = &mut v;
        for key in path.trim_start_matches('/').split('/') {
            at = match key.parse::<usize>() {
                Ok(i) => &mut at[i],
                Err(_) => &mut at[key],
            };
        }
        *at = value;
        v
    }

    #[test]
    fn a_valid_setting_passes() {
        let config = validate_story_bgm(&valid()).unwrap();
        assert!(config.switches());
        assert_eq!(config.cues.len(), 2);
        assert!(validate_story_bgm(&json!({})).is_ok());
        assert!(validate_story_bgm(&json!({"enabled": true, "defaultPlaylistId": LIST})).is_ok());
    }

    #[test]
    fn broken_settings_are_refused() {
        let long_cues: Vec<_> = (0..33).map(|i| json!({"label": format!("c{i}")})).collect();
        for bad in [
            json!({"enabled": true, "extra": 1}),
            json!({"defaultTrackId": TRACK, "defaultPlaylistId": LIST}),
            json!({"defaultTrackId": "not-a-uuid"}),
            json!({"defaultTrackId": "1b4e28ba-2fa1-1d3b-a3f5-ef19b5a7633b"}),
            json!({"defaultTrackId": TRACK.to_uppercase()}),
            json!({"cues": long_cues}),
            with("/cues/0/label", json!("off")),
            with("/cues/0/label", json!(" STOP ")),
            with("/cues/0/label", json!("비  오는 밤")),
            with("/cues/0/label", json!("a/b")),
            with("/cues/0/label", json!("..")),
            with("/cues/0/label", json!("x".repeat(49))),
            with("/cues/0/mood", json!("line\nbreak")),
            with("/cues/0/mood", json!("x".repeat(161))),
            with("/cues/0/mood", json!("from C:\\Music\\rain.mp3")),
            with("/cues/0/mood", json!("\\\\server\\share")),
            with("/cues/0/mood", json!("file:///x")),
            with("/cues/0/trackId", json!("x")),
            with("/cues/0/unknown", json!(1)),
            with("/defaultFallback/videoId", json!("short")),
            with("/defaultFallback/startSeconds", json!(86401)),
            with("/defaultFallback/title", json!("")),
            with("/defaultFallback/title", json!("/Users/me/song")),
            with("/defaultFallback/title", json!("x".repeat(121))),
            with("/defaultFallback/kind", json!("spotify")),
            with("/cues/1/fallback/fileName", json!("../rain.mp3")),
            with("/cues/1/fallback/fileName", json!("rain.mp3.")),
            with("/cues/1/fallback/fileName", json!("rain.mp3 ")),
            with("/cues/1/fallback/fileName", json!("..")),
            with("/cues/1/fallback/fileName", json!("C:rain.mp3")),
            with("/cues/1/fallback/title", json!("content://media/1")),
            with("/cues/1/fallback/title", json!("/storage/emulated/0/a")),
            with("/cues/1/fallback/title", json!("a\u{7}b")),
            json!({"cues": [{"label": "a", "mood": "x".repeat(16 * 1024)}]}),
        ] {
            assert!(validate_story_bgm(&bad).is_err(), "{bad}");
        }
        assert!(validate_story_bgm(&with("/cues/0/mood", json!("x".repeat(160)))).is_ok());
    }

    #[test]
    fn only_a_change_to_bgm_is_checked() {
        let legacy = json!({"title": "x", "bgm": {"enabled": "yes"}}).to_string();
        assert!(check_bgm_change(Some(&legacy), None, Some(r#"{"memo":"m"}"#)).is_ok());
        assert!(check_bgm_change(Some(&legacy), Some(&legacy), None).is_ok());
        assert!(check_bgm_change(Some(&legacy), None, Some(r#"{"bgm":null}"#)).is_ok());
        assert!(check_bgm_change(Some(&legacy), None, Some(r#"{"bgm":{"enabled":2}}"#)).is_err());
        let fixed = json!({"bgm": valid()}).to_string();
        assert!(check_bgm_change(Some(&legacy), None, Some(&fixed)).is_ok());
        assert!(check_bgm_change(None, Some(&legacy), None).is_err());
        assert!(check_bgm_change(None, Some(r#"{"title":"x"}"#), None).is_ok());
    }

    #[test]
    fn the_model_is_told_only_when_music_switches_in_the_scene() {
        let meta = json!({"bgm": valid()}).to_string();
        let prompt = "Scenes:\n{{bgm}}\nUse <bgm>.";
        assert_eq!(
            bgm_prompt(prompt, &meta, "scene", false).as_deref(),
            Some("Scenes:\n- rainy night: quiet, sad rain\n- 비 오는 밤\nUse <bgm>.")
        );
        let print = bgm_prompt_fingerprint(prompt, &meta, "scene", false);
        assert!(print.as_ref().is_some_and(|p| p.len() == 64));
        assert_eq!(bgm_prompt_fingerprint(prompt, &meta, "dm:a:b", false), None);
        assert_eq!(bgm_prompt_fingerprint(prompt, &meta, "scene", true), None);
        assert_eq!(bgm_prompt_fingerprint("  ", &meta, "scene", false), None);
        let off = json!({"bgm": with("/autoSwitch", json!(false))}).to_string();
        assert_eq!(bgm_prompt_fingerprint(prompt, &off, "scene", false), None);
        let empty = json!({"bgm": with("/cues", json!([]))}).to_string();
        assert_eq!(bgm_prompt_fingerprint(prompt, &empty, "scene", false), None);
        let broken = json!({"bgm": {"enabled": "yes"}}).to_string();
        assert_eq!(bgm_prompt_fingerprint(prompt, &broken, "scene", false), None);
        let moved = json!({"bgm": with("/cues/0/mood", json!("calm"))}).to_string();
        assert_ne!(bgm_prompt_fingerprint(prompt, &moved, "scene", false), print);
        assert_ne!(bgm_prompt_fingerprint("Other {{bgm}}", &meta, "scene", false), print);
        let retitled = json!({"title": "new", "bgm": valid()}).to_string();
        assert_eq!(bgm_prompt_fingerprint(prompt, &retitled, "scene", false), print);
    }
}
