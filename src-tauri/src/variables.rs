//! Reads story variables out of the visible events. Nothing here is stored.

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
pub struct Step {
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
    SceneAll,
    ChannelViewers { channel: &'a str, viewers: &'a [String] },
}

/// Where the value of a key last came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// Set by the model or by a value that came from it, not typed by the person.
    pub tainted: bool,
    /// `story_public` or `audience`.
    pub var_scope: &'static str,
}

pub struct Replay {
    pub state: VariableState,
    pub steps: Vec<Step>,
    pub origins: std::collections::BTreeMap<String, Origin>,
}

pub fn sight(tx: &Tx<'_>, story: &str, scope: VisibilityScope<'_>) -> s::Result<s::Sight> {
    let persona = s::active_persona(tx, story)?;
    Ok(match scope {
        VisibilityScope::SceneAll => s::Sight::scene_all(persona),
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
    let sight = sight(tx, story, scope)?;
    let mut state = VariableState::new(panels.iter().map(|p| &p.data));
    let mut steps = vec![];
    let mut origins = std::collections::BTreeMap::new();
    for e in s::events_mentioning(tx, story, MENTIONS, upto.unwrap_or(i64::MAX), &sight)? {
        let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
        if flag(&meta, "literalDraft") || flag(&meta, "scriptNarrate") {
            continue;
        }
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
        for change in state.read(&e.body, by_person) {
            origins.insert(
                change.key.clone(),
                Origin {
                    tainted: !by_person || tainted_keys.contains(&change.key),
                    var_scope,
                },
            );
            steps.push(Step {
                seq: e.seq,
                at_ms: e.at_ms,
                change,
            });
        }
    }
    Ok(Replay { state, steps, origins })
}

/// Changes values by hand in a room. In the scene everyone in the story may know them, elsewhere
/// only the people of that room, the person as played now among them.
pub fn set(tx: &Tx<'_>, story: &str, values: serde_json::Map<String, serde_json::Value>, channel: &str, tainted: &[String]) -> s::Result<()> {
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
    if !tainted.is_empty() {
        meta["varTaintedKeys"] = serde_json::json!(tainted);
    }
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
            meta_json: Some(meta.to_string()),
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
}
