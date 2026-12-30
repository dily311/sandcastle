//! Reads story variables out of the visible events. Nothing here is stored.

use crate::game::{GameVariable, GameVisibility, StoryGameMeta};
use std::collections::BTreeSet;
use story_core::{self as s, StoryTransaction as Tx};
use tavern::{self as t, Applied, StatusPanel, VariableState};

/// Changes made by the person outside a chat message.
pub const KIND: &str = "variables";
const CHANNEL: &str = "notice:variables";
/// Every setter spelling, for the trigram index: `updateVar`, `setvar::`, `addvar::`, …
const MENTIONS: &str = r#""updatevar" OR "var::""#;

pub struct Panel {
    pub id: String,
    pub name: String,
    pub data: StatusPanel,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableStepSource {
    Message,
    Manual,
    Script,
    RegexBridge,
}

pub struct Step {
    pub ordinal: u32,
    pub source: VariableStepSource,
    pub actor_name: Option<String>,
    pub excerpt: Option<String>,
    pub seq: i64,
    pub at_ms: i64,
    pub change: Applied,
}

/// Panels in effect, most specific last.
pub fn panels(tx: &Tx<'_>, story: &str) -> s::Result<Vec<Panel>> {
    Ok(s::library_in_scope(tx, story, "status_panel")?
        .into_iter()
        .filter_map(|item| {
            Some(Panel {
                data: t::parse_status_panel(item.data_json.as_bytes()).ok()?,
                id: item.id,
                name: item.name,
            })
        })
        .collect())
}

/// Who reads the variables: everyone at the scene, or the people of one room.
#[derive(Debug, Clone, Copy)]
pub enum VisibilityScope<'a> {
    /// Everything the person as played now lived through. Only for working things out.
    Everything,
    SceneAll,
    ChannelViewers {
        channel: &'a str,
        viewers: &'a [String],
    },
}

/// Where the value of a key last came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// Set by the model or by a value that came from it, not typed by the person.
    pub tainted: bool,
    /// `story_public` or `audience`.
    pub var_scope: &'static str,
    /// Who was there every time since the value was last set as a whole.
    pub witnesses: BTreeSet<String>,
}

pub struct Replay {
    pub state: VariableState,
    pub credited_days: std::collections::BTreeSet<(String, String)>,
    pub steps: Vec<Step>,
    pub origins: std::collections::BTreeMap<String, Origin>,
    pub game: Option<StoryGameMeta>,
}

impl Replay {
    /// Keys of the game that these people may not know.
    pub fn hidden_from(&self, readers: &[String]) -> BTreeSet<String> {
        let vars = self.game.iter().flat_map(|g| &g.variables);
        vars.filter(|v| !self.knows(v, readers)).map(|v| v.key.clone()).collect()
    }
    fn knows(&self, var: &GameVariable, readers: &[String]) -> bool {
        let all = |test: &dyn Fn(&String) -> bool| !readers.is_empty() && readers.iter().all(test);
        match var.visibility {
            GameVisibility::Public => true,
            GameVisibility::Witnesses => self.origins.get(&var.key).is_some_and(|o| all(&|r| o.witnesses.contains(r))),
            GameVisibility::Private => var.owner_person_id.as_ref().is_some_and(|owner| all(&|r| r == owner)),
            GameVisibility::System => false,
        }
    }
}

/// Values of the game as they really are, whatever any one room knows of them.
pub fn compute(tx: &Tx<'_>, story: &str, panels: &[Panel], upto: Option<i64>, swipe: Option<&s::EventRecord>) -> s::Result<Replay> {
    replay_for_viewers_with_swipe_override(tx, story, panels, VisibilityScope::Everything, upto, swipe)
}

/// Puts the values of the game into what a room knows: all of them for `None`, and otherwise only
/// those that every one of `readers` may know. The others are as if they were not there.
pub fn with_game(room: &mut Replay, truth: &Replay, readers: Option<&[String]>, playing: bool) {
    let Some(game) = &truth.game else { return };
    for var in &game.variables {
        let key = &var.key;
        let known = readers.is_none_or(|r| truth.knows(var, r));
        room.origins.remove(key);
        room.state.values.remove(key);
        let Some(def) = truth.state.defs.get(key).filter(|_| known) else {
            // Without a definition a macro could still ask for it.
            room.state.defs.insert(
                key.clone(),
                t::VariableDef {
                    key: key.clone(),
                    ..Default::default()
                },
            );
            continue;
        };
        let mut def = def.clone();
        def.ai_read &= playing;
        def.ai_write &= playing;
        room.state.defs.insert(key.clone(), def);
        if let Some(value) = truth.state.values.get(key) {
            room.state.values.insert(key.clone(), value.clone());
        }
        if let Some(origin) = truth.origins.get(key) {
            room.origins.insert(key.clone(), origin.clone());
        }
    }
}

/// What the model is told in a room where `readers` are.
pub fn told(
    tx: &Tx<'_>,
    story: &str,
    panels: &[Panel],
    scope: VisibilityScope<'_>,
    upto: Option<i64>,
    readers: &[String],
    playing: bool,
) -> s::Result<VariableState> {
    let mut room = replay_for_viewers(tx, story, panels, scope, upto)?;
    if room.game.as_ref().is_some_and(|g| !g.variables.is_empty()) {
        let truth = compute(tx, story, panels, upto, None)?;
        with_game(&mut room, &truth, Some(readers), playing);
    }
    Ok(room.state)
}

/// The mark on what is written while the game is off, so that turning it on again changes nothing.
pub const SKIPPED: &str = "gameVarSkipped";
pub fn skips(tx: &Tx<'_>, story: &str, playing: bool) -> s::Result<bool> {
    if playing {
        return Ok(false);
    }
    // A story deleted meanwhile still has to keep what was paid for.
    let meta: String = tx.query_row("SELECT meta_json FROM story WHERE id=?", [story], |r| r.get(0))?;
    Ok(StoryGameMeta::of(&meta).is_some_and(|g| !g.variables.is_empty()))
}
pub fn mark_skipped(meta_json: Option<String>) -> s::Result<Option<String>> {
    let mut meta: serde_json::Value = serde_json::from_str(meta_json.as_deref().unwrap_or("{}")).map_err(|_| s::INVALID)?;
    meta.as_object_mut().ok_or(s::INVALID)?.insert(SKIPPED.into(), true.into());
    Ok(Some(meta.to_string()))
}

pub fn sight(tx: &Tx<'_>, story: &str, scope: VisibilityScope<'_>) -> s::Result<s::Sight> {
    let persona = s::active_persona(tx, story)?;
    Ok(match scope {
        VisibilityScope::SceneAll => s::Sight::scene_all(persona),
        VisibilityScope::Everything => s::Sight {
            persona,
            channel: None,
            viewers: vec![],
        },
        VisibilityScope::ChannelViewers { channel: "scene", viewers } => s::Sight {
            persona,
            channel: Some("scene".into()),
            viewers: viewers.to_vec(),
        },
        // Nobody played means no private room is read for anyone. Otherwise the person as played
        // now is always among those who read.
        VisibilityScope::ChannelViewers { channel, viewers } => {
            s::validate_channel(channel)?;
            if persona.as_ref().is_some_and(|p| !viewers.contains(p)) {
                return Err(s::INVALID);
            }
            s::Sight {
                persona,
                channel: Some(channel.into()),
                viewers: viewers.to_vec(),
            }
        }
    })
}

fn flag(meta: &serde_json::Value, key: &str) -> bool {
    meta.get(key).and_then(serde_json::Value::as_bool) == Some(true)
}

/// Replays the changes the reader may see, in story order.
pub fn replay_for_viewers(tx: &Tx<'_>, story: &str, panels: &[Panel], scope: VisibilityScope<'_>, upto: Option<i64>) -> s::Result<Replay> {
    replay_for_viewers_with_swipe_override(tx, story, panels, scope, upto, None)
}

/// As if `swipe` were the event at its place. Nothing is written.
pub fn replay_for_viewers_with_swipe_override(
    tx: &Tx<'_>,
    story: &str,
    panels: &[Panel],
    scope: VisibilityScope<'_>,
    upto: Option<i64>,
    swipe: Option<&s::EventRecord>,
) -> s::Result<Replay> {
    replay_for_viewers_with_options(tx, story, panels, scope, upto, swipe, false)
}

pub fn replay_for_viewers_with_options(
    tx: &Tx<'_>,
    story: &str,
    panels: &[Panel],
    scope: VisibilityScope<'_>,
    upto: Option<i64>,
    swipe: Option<&s::EventRecord>,
    include_excerpts: bool,
) -> s::Result<Replay> {
    let sight = sight(tx, story, scope)?;
    let mut state = VariableState::new(panels.iter().map(|p| &p.data));
    let game = StoryGameMeta::of(&s::story(tx, story)?.meta_json);
    if let Some(game) = &game {
        game.define(&mut state);
    }
    let mut steps = vec![];
    let mut origins = std::collections::BTreeMap::<String, Origin>::new();
    let mut seen = std::collections::BTreeMap::new();
    let mut credited_days = std::collections::BTreeSet::new();
    let upto = upto.unwrap_or(i64::MAX);
    let mut events = s::events_mentioning(tx, story, MENTIONS, upto, &sight)?;
    if let Some(swipe) = swipe.filter(|e| e.seq <= upto) {
        events.retain(|e| e.seq != swipe.seq);
        if sight.sees(swipe) {
            let at = events.partition_point(|e| e.seq < swipe.seq);
            events.insert(at, swipe.clone());
        }
    }
    for e in events {
        let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
        if e.channel == CHANNEL && meta["varScope"] == "audience" {
            s::validate_reserved_event_meta(&e.channel, &e.kind, &e.meta_json)?;
        }
        state.begin_event();
        let mut ordinal = 0;
        let excerpt = if include_excerpts && !s::BOOKKEEPING_KINDS.contains(&e.kind.as_str()) {
            t::history_excerpt(&e.body)
        } else {
            None
        };
        let mut setters = if flag(&meta, "literalDraft") || flag(&meta, "scriptNarrate") {
            vec![]
        } else {
            t::variable_change_spans(&e.body)
        }
        .into_iter()
        .peekable();
        let tainted_keys: Vec<String> = meta
            .get("varTaintedKeys")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let var_scope = if s::is_private_channel(&s::origin_channel(&e)) {
            "audience"
        } else {
            "story_public"
        };
        let by_person = matches!(e.kind.as_str(), "user" | KIND);
        let native_source = if e.kind == KIND {
            VariableStepSource::Manual
        } else {
            VariableStepSource::Message
        };
        let present: BTreeSet<String> = e.audience_ids.iter().chain(&e.actor_id).cloned().collect();
        let mut record = |applied: Option<Applied>, source, is_set: bool| {
            if let Some(change) = applied {
                let tainted = matches!(source, VariableStepSource::RegexBridge | VariableStepSource::Script)
                    || !by_person
                    || tainted_keys.contains(&change.key)
                    || (!is_set && origins.get(&change.key).is_some_and(|o| o.tainted));
                let witnesses = match origins.get(&change.key).filter(|_| !is_set) {
                    Some(before) => before.witnesses.intersection(&present).cloned().collect(),
                    None => present.clone(),
                };
                origins.insert(change.key.clone(), Origin { tainted, var_scope, witnesses });
                if change.from.as_ref() != Some(&change.to) {
                    steps.push(Step {
                        seq: e.seq,
                        ordinal,
                        source,
                        actor_name: e.actor_name.clone(),
                        excerpt: excerpt.clone(),
                        at_ms: e.at_ms,
                        change,
                    });
                    ordinal += 1;
                }
            }
        };
        // Parse the complete body once. A setter split across segments belongs to the
        // segment containing its closing delimiter, even when the opening is much older.
        let mut segment = |end: usize, seg: &serde_json::Value| -> s::Result<()> {
            let skipped = |key: &str| flag(seg, SKIPPED) && game.as_ref().is_some_and(|g| g.variable(key).is_some());
            while let Some(span) = setters.next_if(|span| span.end_byte <= end) {
                if skipped(span.change.key()) {
                    continue;
                }
                record(state.apply_checked(&span.change, by_person), native_source, span.change.is_set());
            }
            if let Some(bridges) = seg.get("bridgeEffects") {
                for effect in bridges.as_array().ok_or(s::INVALID)? {
                    let effect: t::BridgeEffect = serde_json::from_value(effect.clone()).map_err(|_| s::INVALID)?;
                    if skipped(&effect.key) {
                        continue;
                    }
                    record(state.apply_bridge_checked(&effect), VariableStepSource::RegexBridge, true);
                }
            }
            for entry in seg["scriptEffects"].as_array().into_iter().flatten() {
                let (Some(id), Some(trigger)) = (entry["logicalScriptId"].as_str(), entry["triggerKey"].as_str()) else {
                    continue;
                };
                let identity = (id.to_owned(), trigger.to_owned());
                if trigger.starts_with("day:") {
                    credited_days.insert(identity.clone());
                }
                if *seen.entry(identity).or_insert(e.seq) != e.seq {
                    continue;
                }
                for op in entry["ops"].as_array().into_iter().flatten() {
                    if let Ok(effect) = serde_json::from_value::<script_core::ScriptEffect>(op.clone()) {
                        if let Some(change) = effect.variable_change().filter(|c| !skipped(c.key())) {
                            record(state.apply_checked(&change, true), VariableStepSource::Script, change.is_set());
                        }
                    }
                }
            }
            Ok(())
        };
        let journal = &meta["continuationJournal"];
        if let Some(journal) = journal.as_array().or_else(|| journal["segments"].as_array()) {
            for seg in journal {
                let end = seg["bodyEndByte"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or(s::INVALID)?;
                if !e.body.is_char_boundary(end) {
                    return Err(s::INVALID);
                }
                segment(end, seg)?;
            }
        } else {
            segment(e.body.len(), &meta)?;
        }
        state.end_event();
    }
    Ok(Replay {
        state,
        steps,
        origins,
        credited_days,
        game,
    })
}

/// Changes values by hand in a room. In the scene everyone in the story may know them, elsewhere
/// only the people of that room, the person as played now among them.
#[cfg(test)]
pub fn set(tx: &Tx<'_>, story: &str, values: serde_json::Map<String, serde_json::Value>, channel: &str, tainted: &[String]) -> s::Result<()> {
    set_with_effects(tx, story, values, channel, tainted, &[])
}

pub fn set_with_effects(
    tx: &Tx<'_>,
    story: &str,
    values: serde_json::Map<String, serde_json::Value>,
    channel: &str,
    tainted: &[String],
    entries: &[serde_json::Value],
) -> s::Result<()> {
    let record = s::story(tx, story)?;
    if tainted.iter().any(|k| !values.contains_key(k)) {
        return Err(s::INVALID);
    }
    let body = format!("<updateVar>{}</updateVar>", serde_json::json!({ "set": values }));
    // A closing tag inside a value would end the block early.
    let body = body.replacen("</", "<\\/", body.matches("</").count() - 1);
    let found = t::variable_changes(&body).len();
    if found == 0 || found != values.len() {
        return Err(s::INVALID);
    }
    s::validate_channel(channel)?;
    let (audience, mut meta) = if channel == "scene" {
        (record.persona_id.iter().cloned().collect(), serde_json::json!({"varScope": "story_public"}))
    } else if s::is_private_channel(channel) {
        (
            s::room_audience(tx, story, channel)?,
            serde_json::json!({"varScope": "audience", "varChannel": channel}),
        )
    } else {
        return Err(s::INVALID);
    };
    if !entries.is_empty() {
        meta["scriptEffects"] = serde_json::json!(entries);
    }
    if !tainted.is_empty() {
        meta["varTaintedKeys"] = serde_json::json!(tainted);
    }
    let encoded = meta.to_string();
    s::validate_reserved_event_meta(CHANNEL, KIND, &encoded)?;
    s::append_event(
        tx,
        s::AppendEventInput {
            story_id: story.into(),
            uid: None,
            channel: CHANNEL.into(),
            kind: KIND.into(),
            audience_ids: audience,
            actor_id: record.persona_id,
            place: None,
            body,
            at_ms: None,
            meta_json: Some(encoded),
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ipc::view, story_store::StoryStore};
    use serde_json::json;
    use story_core::EventMutation::{EditBody, SelectSwipe, SoftDelete};

    fn say(tx: &Tx<'_>, story: &str, kind: &str, body: &str) -> s::Result<i64> {
        let actor = if kind == "user" { "me" } else { "y" };
        Ok(s::append_event(
            tx,
            s::AppendEventInput {
                story_id: story.into(),
                uid: None,
                channel: "scene".into(),
                kind: kind.into(),
                actor_id: Some(actor.into()),
                place: None,
                body: body.into(),
                audience_ids: vec!["me".into(), "y".into()],
                at_ms: None,
                meta_json: None,
            },
        )?
        .seq)
    }
    fn hp(tx: &Tx<'_>, story: &str, upto: Option<i64>) -> s::Result<String> {
        let found = view(tx, story, upto, VisibilityScope::SceneAll)?;
        Ok(found.variables.into_iter().find(|v| v.key == "hp").unwrap().value_json)
    }
    fn panel(tx: &Tx<'_>, name: &str, scope: &str, owner: Option<&str>, data: serde_json::Value) -> s::Result<()> {
        s::library_upsert(
            tx,
            s::LibraryInput {
                id: None,
                kind: "status_panel".into(),
                name: name.into(),
                scope: scope.into(),
                scope_id: owner.map(Into::into),
                enabled: true,
                sort_order: 0,
                data_json: data.to_string(),
                raw_json: None,
            },
        )
        .map(drop)
    }
    async fn seeded(dir: &std::path::Path) -> StoryStore {
        let store = StoryStore::open_file(dir).unwrap();
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','나','persona',0,0),('y','유나','character',0,0);
                     INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','me',0,0,0);",
                )?;
                s::add_cast_member(tx, "s", "y")?;
                panel(
                    tx,
                    "상태",
                    "character",
                    Some("y"),
                    json!({"variables":[{"key":"hp","kind":"number","default":50,"max":100,"aiWrite":true}],"template":"{{char}}: {{getvar::hp}}"}),
                )
            })
            .await
            .unwrap();
        store
    }

    #[tokio::test]
    async fn values_follow_swipes_edits_deletes_and_branches() {
        let dir = tempfile::tempdir().unwrap();
        let store = seeded(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                let hook = memory_core::MemoryMutationHook;
                let change = |n: i32| format!("음… <updateVar>{{\"add\":{{\"hp\":{n}}}}}</updateVar>");
                assert_eq!(hp(tx, "s", None)?, "50");
                say(tx, "s", "user", "안녕")?;
                let hit = say(tx, "s", "assistant", &change(-10))?;
                let heal = say(tx, "s", "assistant", &change(5))?;
                assert_eq!((hp(tx, "s", None)?.as_str(), hp(tx, "s", Some(hit))?.as_str()), ("45", "40"));

                s::append_swipe(tx, &hook, "s", hit, change(-30))?;
                assert_eq!(hp(tx, "s", None)?, "25");
                s::mutate_event(tx, &hook, "s", hit, SelectSwipe(0))?;
                assert_eq!(hp(tx, "s", None)?, "45");

                let branch = s::fork_story(tx, "s", Some(hit), "branch")?.id;
                assert_eq!(hp(tx, &branch, None)?, "40");
                s::mutate_event(tx, &hook, &branch, hit, EditBody("아무 일도 없었다".into()))?;
                assert_eq!((hp(tx, &branch, None)?.as_str(), hp(tx, "s", None)?.as_str()), ("50", "45"));

                set(
                    tx,
                    &branch,
                    serde_json::from_value(json!({"hp":70,"note":"</updateVar> 이상한 값"})).unwrap(),
                    "scene",
                    &[],
                )?;
                assert_eq!((hp(tx, &branch, None)?.as_str(), hp(tx, "s", None)?.as_str()), ("70", "45"));
                let shown = view(tx, &branch, None, VisibilityScope::SceneAll)?;
                assert_eq!(shown.panels[0].html, "유나: 70");
                assert_eq!(shown.variables[1].value_json, "\"</updateVar> 이상한 값\"");
                assert!(!shown.variables[1].defined);

                s::mutate_event(tx, &hook, "s", heal, SoftDelete)?;
                assert_eq!(hp(tx, "s", None)?, "40");
                let panels = panels(tx, "s")?;
                let steps = replay_for_viewers(tx, "s", &panels, VisibilityScope::SceneAll, None)?.steps;
                assert_eq!(steps.iter().map(|x| (x.seq, x.change.to.clone())).collect::<Vec<_>>(), [(hit, json!(40))]);
                assert!(set(tx, "s", Default::default(), "scene", &[]).is_err());
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn specific_panels_win_and_branches_keep_story_panels() {
        let dir = tempfile::tempdir().unwrap();
        let store = seeded(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                let number = |n: i32| json!({"variables":[{"key":"hp","kind":"number","default":n}]});
                panel(tx, "전체", "global", None, number(1))?;
                assert_eq!(hp(tx, "s", None)?, "50");
                panel(tx, "이야기", "story", Some("s"), number(7))?;
                assert_eq!(hp(tx, "s", None)?, "7");
                say(tx, "s", "user", "hi")?;
                let branch = s::fork_story(tx, "s", Some(1), "b")?.id;
                assert_eq!(hp(tx, &branch, None)?, "7");
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn hand_changes_stay_out_of_the_story_text() {
        let dir = tempfile::tempdir().unwrap();
        let store = seeded(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                say(tx, "s", "user", "안녕")?;
                set(tx, "s", serde_json::from_value(json!({"hp":1})).unwrap(), "scene", &[])?;
                let read = s::read_view::snapshot(tx, "s", "me")?;
                assert_eq!(read.chapters.iter().flatten().count(), 1);
                assert_eq!(s::latest_channel_seq(tx, "s", "scene")?, 1);
                Ok(())
            })
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn variables_journal_replays_by_closing_byte_and_deduplicates_across_lineage() {
        let dir = tempfile::tempdir().unwrap();
        let store = seeded(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                let hook = memory_core::MemoryMutationHook;
                let effect = |key: &str, n: i32| json!({"logicalScriptId":"logical","triggerKey":key,"ops":[{"type":"add","key":"hp","delta":n}]});
                let a = effect("day:2026-12-28", 5);
                let b = effect("second", 2);
                let first = "안녕 {{setvar::hp::10}}<updateVar>{\"set\":{\"hp\":2";
                let body = format!("{first}0}}}}</updateVar><sm");
                let seq = say(tx, "s", "assistant", &body)?;
                let journal = json!([{"bodyEndByte":first.len(),"scriptEffects":[a]},{"bodyEndByte":body.len(),"scriptEffects":[b]}]);
                s::mutate_event(
                    tx,
                    &hook,
                    "s",
                    seq,
                    s::EventMutation::EditMeta(json!({"continuationJournal":journal}).to_string()),
                )?;
                let replay = replay_for_viewers(tx, "s", &panels(tx, "s")?, VisibilityScope::SceneAll, None)?;
                assert_eq!(
                    replay.steps.iter().map(|s| s.change.to.clone()).collect::<Vec<_>>(),
                    [json!(10), json!(15), json!(20), json!(22)]
                );
                assert!(replay.origins["hp"].tainted);
                assert_eq!(replay.credited_days.len(), 1);
                let cont = |n| s::EventMutation::AppendContinuation {
                    combined_body: format!("{}.", &body[..body.len() - 3]),
                    trim_prev_bytes: n,
                };
                assert!(s::mutate_event(tx, &hook, "s", seq, cont(body.len() - 1)).is_err());
                let e = s::mutate_event(tx, &hook, "s", seq, cont(3))?;
                let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap();
                let j = &meta["continuationJournal"];
                assert_eq!(j[1]["bodyEndByte"], body.len() - 3);
                assert_eq!(j[2]["bodyEndByte"], e.body.len());
                let fork = s::fork_story(tx, "s", Some(seq), "child")?.id;
                let (alt, _) = s::append_swipe(tx, &hook, &fork, seq, "other".into())?;
                s::validate_reserved_event_meta("scene", "assistant", &alt.meta_json)?;
                let wait: serde_json::Value = serde_json::from_str(&alt.meta_json).unwrap();
                assert_eq!(&wait["otherContinuationJournal"]["0"], j);
                assert_eq!(hp(tx, &fork, None)?, "50");
                s::mutate_event(tx, &hook, &fork, seq, SelectSwipe(0))?;
                assert_eq!(hp(tx, &fork, None)?, "22");
                let e = s::mutate_event(tx, &hook, &fork, seq, EditBody("edited {{setvar::hp::30}}".into()))?;
                let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap();
                assert!(meta.get("continuationJournal").is_none());
                assert_eq!(meta["scriptEffects"], json!([a, b]));
                let dup = say(tx, &fork, "assistant", "duplicate")?;
                s::mutate_event(tx, &hook, &fork, dup, s::EventMutation::EditMeta(json!({"scriptEffects":[a]}).to_string()))?;
                assert_eq!(hp(tx, &fork, None)?, "37");
                assert_eq!(hp(tx, "s", None)?, "22");
                for (kind, marker) in [
                    ("user", "literalDraft"),
                    ("assistant", "literalDraft"),
                    ("system", "literalDraft"),
                    ("system", "scriptNarrate"),
                ] {
                    let n = say(tx, &fork, kind, "{{setvar::hp::99}}")?;
                    s::mutate_event(tx, &hook, &fork, n, s::EventMutation::EditMeta(json!({(marker):true}).to_string()))?;
                }
                assert_eq!(hp(tx, &fork, None)?, "37");
                say(tx, &fork, "user", "{{setvar::hp::37}}")?;
                assert!(!replay_for_viewers(tx, &fork, &panels(tx, &fork)?, VisibilityScope::SceneAll, None)?.origins["hp"].tainted);
                Ok(())
            })
            .await
            .unwrap();
    }

    fn heard(tx: &Tx<'_>, channel: &str, kind: &str, body: &str, audience: &[&str]) -> s::Result<i64> {
        let actor = if kind == "user" { "me" } else { audience[audience.len() - 1] };
        Ok(s::append_event(
            tx,
            s::AppendEventInput {
                story_id: "s".into(),
                uid: None,
                channel: channel.into(),
                kind: kind.into(),
                actor_id: Some(actor.into()),
                place: None,
                body: body.into(),
                audience_ids: audience.iter().map(|x| (*x).into()).collect(),
                at_ms: None,
                meta_json: None,
            },
        )?
        .seq)
    }
    async fn played(dir: &std::path::Path) -> StoryStore {
        let store = seeded(dir).await;
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('m','민지','character',0,0)")?;
                s::add_cast_member(tx, "s", "m")?;
                let var = |key: &str, visibility: &str| json!({"key": key, "type": "text", "initial": "", "visibility": visibility});
                let mut meta = Some(
                    json!({"game": {"version": 1, "variables": [
                        var("선물", "witnesses"), var("날씨", "public"), var("지갑", "private"), var("플래그", "system"),
                        {"key": "호감도", "type": "number", "initial": "10", "min": 0, "max": 100, "visibility": "witnesses"},
                    ]}})
                    .to_string(),
                );
                crate::game::settle_change(None, Some("me"), &mut meta, &mut None)?;
                tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [meta])?;
                Ok(())
            })
            .await
            .unwrap();
        store
    }
    fn room_knows(tx: &Tx<'_>, channel: &str, readers: &[&str], key: &str) -> String {
        let readers: Vec<String> = readers.iter().map(|x| (*x).into()).collect();
        let scope = match channel {
            "scene" => VisibilityScope::SceneAll,
            channel => VisibilityScope::ChannelViewers { channel, viewers: &readers },
        };
        let mut state = told(tx, "s", &panels(tx, "s").unwrap(), scope, None, &readers, true).unwrap();
        let lines = state.prompt_lines().join("\n");
        let macro_text = state.expand_for_prompt(&format!("{{{{getvar::{key}}}}}"));
        assert_eq!(lines.contains(key), !macro_text.is_empty(), "{lines}");
        macro_text
    }

    #[tokio::test]
    async fn a_surprise_reaches_no_room_that_was_not_there() {
        let dir = tempfile::tempdir().unwrap();
        let store = played(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                heard(
                    tx,
                    "scene",
                    "assistant",
                    "골랐다. {{setvar::선물::목도리}}{{setvar::지갑::3만원}}{{setvar::날씨::눈}}{{setvar::플래그::깜짝}}{{addvar::호감도::5}}",
                    &["me", "y"],
                )?;
                let yuna = |key| room_knows(tx, "dm:y", &["me", "y"], key);
                let minji = |key| room_knows(tx, "dm:m", &["me", "m"], key);
                assert_eq!(
                    [yuna("선물"), yuna("날씨"), yuna("지갑"), yuna("플래그"), yuna("호감도")],
                    ["목도리", "눈", "", "", "15"]
                );
                assert_eq!(
                    [minji("선물"), minji("날씨"), minji("지갑"), minji("플래그"), minji("호감도")],
                    ["", "눈", "", "", ""]
                );
                assert_eq!(room_knows(tx, "scene", &["me", "y", "m"], "선물"), "");
                assert_eq!(room_knows(tx, "scene", &["me"], "지갑"), "3만원");

                // Seeing only the last step does not tell what it all adds up to.
                heard(tx, "scene", "assistant", "웃었다. {{addvar::호감도::5}}", &["me", "y", "m"])?;
                assert_eq!((minji("호감도").as_str(), yuna("호감도").as_str()), ("", "20"));
                heard(tx, "scene", "assistant", "처음부터. {{setvar::호감도::40}}", &["me", "y", "m"])?;
                assert_eq!(minji("호감도"), "40");

                // Whoever is played now, the purse stays with who had it.
                tx.execute_batch(
                    "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('you','너','persona',0,0); UPDATE story SET persona_id='you' WHERE id='s';",
                )?;
                assert_eq!(room_knows(tx, "scene", &["you"], "지갑"), "");
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn what_was_written_while_the_game_was_off_never_counts_later() {
        let dir = tempfile::tempdir().unwrap();
        let store = played(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                let hook = memory_core::MemoryMutationHook;
                let love = |tx: &Tx<'_>| compute(tx, "s", &[], None, None).unwrap().state.get("호감도").unwrap();
                let add = "{{addvar::호감도::5}}{{addvar::hp::1}}";
                let seq = say(tx, "s", "assistant", &format!("하나 {add}"))?;
                let body = s::winner(tx, "s", seq)?.body;
                let more = s::EventMutation::AppendContinuation {
                    combined_body: format!("{body} 둘 {add}"),
                    trim_prev_bytes: 0,
                };
                let e = s::mutate_event(tx, &hook, "s", seq, more)?;
                assert_eq!(love(tx), json!(20));
                let mut meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap();
                meta["continuationJournal"][1][SKIPPED] = true.into();
                let kept = s::mutate_event(tx, &hook, "s", seq, s::EventMutation::EditMeta(meta.to_string()))?;
                s::validate_reserved_event_meta("scene", "assistant", &kept.meta_json)?;
                assert_eq!(love(tx), json!(15));
                // Values that are not the game's go on as before.
                assert_eq!(compute(tx, "s", &[], None, None)?.state.get("hp"), Some(json!(2)));

                let (e, _) = s::append_swipe(tx, &hook, "s", seq, format!("다시 {add}"))?;
                s::mutate_event(tx, &hook, "s", seq, s::EventMutation::EditMeta(mark_skipped(Some(e.meta_json))?.unwrap()))?;
                assert_eq!(love(tx), json!(10));
                s::mutate_event(tx, &hook, "s", seq, SelectSwipe(0))?;
                assert_eq!(love(tx), json!(15));
                s::mutate_event(tx, &hook, "s", seq, SelectSwipe(1))?;
                assert_eq!(love(tx), json!(10));
                assert!(skips(tx, "s", false)? && !skips(tx, "s", true)?);
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_gift_changes_hands_once_in_each_line_of_the_story() {
        let dir = tempfile::tempdir().unwrap();
        let store = played(dir.path()).await;
        store
            .db
            .execute_write(|tx| {
                let mut meta: serde_json::Value = serde_json::from_str(&s::story(tx, "s")?.meta_json).unwrap();
                let bag = json!({"key": "가방", "type": "list", "initial": "[\"목도리\",\"</b>책\",\"목도리\"]", "visibility": "private"});
                meta["game"]["variables"].as_array_mut().unwrap().push(bag);
                tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [meta.to_string()])?;
                let bag = |tx: &Tx<'_>, id: &str| t::text(&compute(tx, id, &[], None, None).unwrap().state.get("가방").unwrap());
                let gift = |story: &str, action: &str, item: &str| crate::game::Gift {
                    story: story.into(),
                    action: action.into(),
                    key: "가방".into(),
                    item: item.into(),
                    recipient: "y".into(),
                    audience: vec!["me".into(), "y".into()],
                    body: "유나에게 목도리를 건넸다.".into(),
                    place: Some("카페".into()),
                };
                let start = say(tx, "s", "user", "안녕")?;
                let before = s::fork_story(tx, "s", Some(start), "before")?.id;
                let (e, again) = crate::game::give(tx, &gift("s", "one", "목도리"))?;
                assert!(!again);
                assert_eq!(
                    (e.place.as_deref(), s::strip_hidden_tags(&e.body).as_str()),
                    (Some("카페"), "유나에게 목도리를 건넸다.")
                );
                assert_eq!(bag(tx, "s"), "[\"</b>책\",\"목도리\"]");
                let (same, again) = crate::game::give(tx, &gift("s", "one", "목도리"))?;
                assert_eq!((same.seq, again), (e.seq, true));
                let after = s::fork_story(tx, "s", Some(e.seq), "after")?.id;
                assert!(crate::game::give(tx, &gift(&after, "one", "목도리"))?.1);
                assert!(!crate::game::give(tx, &gift(&before, "one", "목도리"))?.1);
                assert_eq!(bag(tx, "s"), bag(tx, &before));
                crate::game::give(tx, &gift("s", "two", "</b>책"))?;
                assert_eq!(bag(tx, "s"), "[\"목도리\"]");
                assert_eq!(crate::game::give(tx, &gift("s", "three", "없는 것")).unwrap_err().code(), "ITEM_NOT_HELD");
                let mut absent = gift("s", "four", "목도리");
                absent.recipient = "m".into();
                assert!(crate::game::give(tx, &absent).is_err());
                Ok(())
            })
            .await
            .unwrap();
    }
}
