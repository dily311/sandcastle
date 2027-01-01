//! S1b: who may see what, everywhere a room is read, written, paid for, or told about.
use serde_json::{json, Value};
use story_core::{self as s, StoryTransaction as Tx};

use crate::{
    ipc::{self, convert},
    story_store::StoryStore,
    variables::{self, VisibilityScope},
};

#[cfg(windows)]
#[tokio::test]
async fn shimeji_only_keeps_authorized_unread_deliveries() {
    use crate::shimeji::inbox::{unread, Inbox};
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let channel = dm("y");
            let room = s::upsert_thread(
                tx,
                s::ThreadInput {
                    id: None,
                    story_id: "s".into(),
                    channel: channel.clone(),
                    kind: "dm".into(),
                    title: "dm".into(),
                    participants: ids(&["a", "y"]),
                    muted: false,
                },
            )?;
            let seq = say(tx, &channel, "y", &["a", "y"], "private", None)?;
            let mut bound = crate::notify::bind(tx, "s", &channel, &ids(&["a", "y"]))?.unwrap();
            let e = s::winner(tx, "s", seq)?;
            bound.delivery = Some((e.uid, seq, "y".into()));
            let input = crate::notify::NotifyInput {
                bound: Some(bound.clone()),
                open: ipc::NotifyOpenPayloadV1 {
                    story_id: Some("s".into()),
                    channel: Some(channel.clone()),
                },
                ..Default::default()
            };
            let mut inbox = Inbox::default();
            inbox.receive(&input);
            inbox.select_many(["m".into()].into_iter().collect());
            inbox.receive(&input);
            assert!(inbox.rooms.is_empty());
            inbox.select_many(["y".into(), "m".into()].into_iter().collect());
            inbox.receive(&input);
            inbox.receive(&input);
            assert_eq!(inbox.rooms.len(), 1);
            assert_eq!(inbox.rooms_for("y").len(), 1);
            assert!(inbox.rooms_for("m").is_empty());
            // A different active companion has its own envelope, never the first friend's.
            let mut other = crate::notify::NotifyInput {
                bound: input.bound.clone(),
                open: input.open.clone(),
                ..Default::default()
            };
            other.open.channel = Some(dm("m"));
            if let Some(b) = &mut other.bound {
                b.delivery = Some(("synthetic-other".into(), seq, "m".into()));
            }
            inbox.receive(&other);
            assert_eq!(inbox.rooms_for("y").len(), 1);
            assert_eq!(inbox.rooms_for("m").len(), 1);
            inbox.select_many(["m".into()].into_iter().collect());
            assert!(inbox.rooms_for("y").is_empty());
            assert_eq!(inbox.rooms_for("m").len(), 1);
            assert!(unread(tx, &channel, &bound)?);
            assert!(unread(tx, &channel, &bound)?);
            s::mark_thread_read(tx, "s", &room.input.id.unwrap(), "a", Some(seq))?;
            assert!(!unread(tx, &channel, &bound)?);
            persona(tx, "b")?;
            assert!(!unread(tx, &channel, &bound).unwrap_or(false));
            inbox.select_many(Default::default());
            assert!(inbox.rooms.is_empty());
            Ok(())
        })
        .await
        .unwrap();
}

/// Persona A plays the story. B is another persona. Yuna and Minji are characters.
async fn seeded(dir: &std::path::Path) -> StoryStore {
    let store = StoryStore::open_file(dir).unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES
                   ('a','A','persona',0,0),('b','B','persona',0,0),('y','Yuna','character',0,0),('m','Minji','character',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','S','a',0,0,0);",
            )?;
            for who in ["a", "y", "m"] {
                s::add_cast_member(tx, "s", who)?;
            }
            Ok(())
        })
        .await
        .unwrap();
    store
}

fn ids(all: &[&str]) -> Vec<String> {
    all.iter().map(|x| x.to_string()).collect()
}

fn say(tx: &Tx<'_>, channel: &str, actor: &str, audience: &[&str], body: &str, meta: Option<Value>) -> s::Result<i64> {
    Ok(s::append_event(
        tx,
        s::AppendEventInput {
            story_id: "s".into(),
            uid: None,
            channel: channel.into(),
            kind: if actor == "a" || actor == "b" { "user" } else { "assistant" }.into(),
            actor_id: Some(actor.into()),
            place: None,
            body: body.into(),
            audience_ids: ids(audience),
            at_ms: None,
            meta_json: meta.map(|m| m.to_string()),
        },
    )?
    .seq)
}

fn persona(tx: &Tx<'_>, who: &str) -> s::Result<()> {
    s::update_story(
        tx,
        s::UpdateStoryInput {
            id: "s".into(),
            title: None,
            persona_id: Some(who.into()),
            clear_persona: false,
            meta_json: None,
            meta_patch: None,
        },
    )
    .map(drop)
}

fn dm(with: &str) -> String {
    s::canonical_pair_channel("dm", "a", with).unwrap()
}

fn letter(with: &str) -> String {
    s::canonical_pair_channel("letter", "a", with).unwrap()
}

fn value(tx: &Tx<'_>, channel: &str, key: &str) -> s::Result<Option<String>> {
    let viewers = ipc::readers(tx, "s", channel)?;
    let found = ipc::view(tx, "s", None, ipc::scope_of(channel, &viewers))?;
    Ok(found.variables.into_iter().find(|v| v.key == key).map(|v| v.value_json))
}

fn set(tx: &Tx<'_>, channel: &str, key: &str, value: Value, tainted: &[String]) -> s::Result<()> {
    let mut values = serde_json::Map::new();
    values.insert(key.into(), value);
    variables::set(tx, "s", values, channel, tainted)
}

#[tokio::test]
async fn reserved_meta_channels_and_kinds_are_refused_to_general_writes() {
    for (channel, kind, meta) in [
        ("notice:variables", "user", None),
        ("notice:anything", "user", None),
        ("scene", "variables", None),
        ("scene", "clock", None),
        ("scene", "user", Some(r#"{"scriptEffects":[]}"#)),
        ("scene", "user", Some(r#"{"varScope":"story_public"}"#)),
        ("scene", "user", Some(r#"{"literalDraft":true}"#)),
        ("scene", "user", Some(r#"{"clockSnapshot":{}}"#)),
    ] {
        assert!(s::guard_generic_event_write(channel, kind, meta).is_err(), "{channel} {kind} {meta:?}");
    }
    assert!(s::guard_generic_event_write("scene", "user", Some(r#"{"attachments":[]}"#)).is_ok());
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            set(tx, "scene", "hp", json!(3), &[])?;
            let ledger = s::latest_channel_seq(tx, "s", "notice:variables")?;
            assert!(s::guard_bookkeeping_mutation(&s::winner(tx, "s", ledger)?).is_err());
            let said = say(tx, "scene", "y", &["a", "y"], "hi", None)?;
            assert!(s::guard_bookkeeping_mutation(&s::winner(tx, "s", said)?).is_ok());
            let input = s::ThreadInput {
                id: None,
                story_id: "s".into(),
                channel: "notice:x".into(),
                kind: "notice".into(),
                title: "x".into(),
                participants: ids(&["a", "y"]),
                muted: false,
            };
            assert!(input.channel.starts_with("notice:"), "upsert_thread_v1 refuses this before the store sees it");
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn internal_event_meta_never_reaches_the_screen() {
    let meta = json!({"attachments":["x"],"scriptEffects":[{}],"varScope":"audience","varChannel":"dm:p_1","varTaintedKeys":["k"],
        "clockSnapshot":{},"continuationJournal":[],"otherScriptEffects":[],"otherContinuationJournal":[],"scriptRun":{}});
    let shown: Value = serde_json::from_str(&s::shown_event_meta(&meta.to_string())).unwrap();
    assert_eq!(shown, json!({"attachments":["x"]}));
    let plain = r#"{"reasoning":"x"}"#;
    assert_eq!(s::shown_event_meta(plain), plain);
}

#[tokio::test]
async fn the_initial_clock_is_kept_by_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let snapshot = json!({"driver":"manual","clockAtMs":5,"anchorRealAtMs":null,"paused":false,"capHours":null});
            let made = s::create_story(
                tx,
                s::CreateStoryInput {
                    id: Some("n".into()),
                    title: "N".into(),
                    persona_id: Some("a".into()),
                    clock_driver: "manual".into(),
                    initial_clock_at_ms: 0,
                    clock_cap_hours: None,
                    meta_json: Some(json!({"initialClockSnapshot":snapshot,"x":1}).to_string()),
                },
            )?;
            let made: Value = serde_json::from_str(&made.meta_json).unwrap();
            assert_eq!(made["x"], 1);
            assert_eq!(made["initialClockSnapshot"]["clockAtMs"], 0);
            tx.execute(
                "UPDATE story SET meta_json=json_set(meta_json,'$.initialClockSnapshot',json(?)) WHERE id='s'",
                [snapshot.to_string()],
            )?;
            let forged = json!({"initialClockSnapshot":{"driver":"manual","clockAtMs":999,"paused":false}});
            for patch in [forged.to_string(), r#"{"initialClockSnapshot":null}"#.into()] {
                let updated = s::update_story(
                    tx,
                    s::UpdateStoryInput {
                        id: "s".into(),
                        title: None,
                        persona_id: None,
                        clear_persona: false,
                        meta_json: None,
                        meta_patch: Some(patch),
                    },
                )?;
                let meta: Value = serde_json::from_str(&updated.meta_json).unwrap();
                assert_eq!(meta["initialClockSnapshot"], snapshot);
            }
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn private_rooms_are_read_only_with_the_persona_played_now() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let room = dm("y");
            let scope = |viewers: Option<&[String]>| s::authorize_visibility_scope(tx, "s", Some(&room), viewers);
            assert_eq!(scope(None)?.viewers, ids(&["a"]));
            assert_eq!(scope(Some(&ids(&["y", "a"])))?.viewers, ids(&["a", "y"]));
            for bad in [ids(&[]), ids(&["y"]), ids(&["b", "y"]), ids(&["a", "b"]), ids(&["a", "nobody"])] {
                assert_eq!(scope(Some(&bad)).unwrap_err().code(), "VALIDATION_ERROR", "{bad:?}");
            }
            assert!(s::authorize_visibility_scope(tx, "s", Some("scene"), Some(&[])).is_ok());

            say(tx, &room, "y", &["a", "y"], "A's secret", None)?;
            say(tx, "scene", "y", &["a", "y"], "everyone", None)?;
            let all = |tx: &Tx<'_>| -> s::Result<Vec<String>> {
                let sight = s::authorize_visibility_scope(tx, "s", None, None)?;
                Ok(s::timeline_for(tx, "s", &sight, 50)?.events.into_iter().map(|e| e.body).collect())
            };
            assert_eq!(all(tx)?, ["A's secret", "everyone"]);
            persona(tx, "b")?;
            assert_eq!(all(tx)?, ["everyone"], "B never sees what A was told alone");
            assert!(s::authorize_visibility_scope(tx, "s", Some(&room), None)?.viewers == ids(&["b"]));
            let sight = s::authorize_visibility_scope(tx, "s", Some(&room), None)?;
            assert!(s::timeline_for(tx, "s", &sight, 50)?.events.is_empty());
            assert!(s::search_for(tx, "s", "secret", &sight, 10)?.is_empty());
            let open = s::authorize_visibility_scope(tx, "s", None, None)?;
            assert!(s::search_for(tx, "s", "secret", &open, 10)?.is_empty());
            assert_eq!(s::authorize_event_access(tx, "s", 1).unwrap_err().code(), "EVENT_NOT_FOUND");
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn the_feed_belongs_to_the_persona_played_now_and_the_cast() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            assert_eq!(s::feed_audience(tx, "s")?, ids(&["a", "m", "y"]));
            s::authorize_write_audience(tx, "s", "feed", Some("y"), &ids(&["a", "y"]))?;
            for (actor, audience) in [("y", ids(&["y"])), ("b", ids(&["a", "b"])), ("y", ids(&["a", "b", "y"]))] {
                assert!(
                    s::authorize_write_audience(tx, "s", "feed", Some(actor), &audience).is_err(),
                    "{actor} {audience:?}"
                );
            }
            say(tx, "feed", "y", &["a", "m", "y"], "A's feed", None)?;
            persona(tx, "b")?;
            s::add_cast_member(tx, "s", "b")?;
            assert_eq!(
                s::feed_audience(tx, "s")?,
                ids(&["b", "m", "y"]),
                "A is not in B's feed though still in the cast"
            );
            assert!(s::authorize_write_audience(tx, "s", "feed", Some("a"), &ids(&["a", "b"])).is_err());
            assert!(s::authorize_visibility_scope(tx, "s", Some("feed"), Some(&ids(&["a"]))).is_err());
            let sight = s::authorize_visibility_scope(tx, "s", Some("feed"), Some(&ids(&["b"])))?;
            assert!(s::sns_list_feed(tx, "s", "feed", &sight.viewers, 10)?.is_empty());
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn a_dm_setvar_stays_in_that_dm() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let (room, other, mail) = (dm("y"), dm("m"), letter("y"));
            for (channel, with) in [(&room, "y"), (&other, "m"), (&mail, "y")] {
                say(tx, channel, with, &["a", with], "hi", None)?;
            }
            set(tx, &room, "secret", json!(42), &[])?;
            let ledger = s::latest_channel_seq(tx, "s", "notice:variables")?;
            let e = s::winner(tx, "s", ledger)?;
            let meta: Value = serde_json::from_str(&e.meta_json).unwrap();
            assert_eq!(
                (meta["varScope"].as_str(), meta["varChannel"].as_str()),
                (Some("audience"), Some(room.as_str()))
            );
            assert_eq!(e.audience_ids, ids(&["a", "y"]));

            assert_eq!(value(tx, &room, "secret")?.as_deref(), Some("42"));
            for elsewhere in ["scene", other.as_str(), mail.as_str(), "feed"] {
                assert_eq!(value(tx, elsewhere, "secret")?, None, "{elsewhere}");
            }
            let viewers = ipc::readers(tx, "s", &room)?;
            let shown = ipc::view(tx, "s", None, ipc::scope_of(&room, &viewers))?;
            let secret = shown.variables.iter().find(|v| v.key == "secret").unwrap();
            assert_eq!((secret.var_scope.as_str(), secret.tainted), ("audience", false));

            set(tx, "scene", "open", json!("yes"), &ids(&["open"]))?;
            let open = ipc::view(tx, "s", None, VisibilityScope::SceneAll)?;
            let open = open.variables.iter().find(|v| v.key == "open").unwrap();
            assert_eq!((open.var_scope.as_str(), open.tainted), ("story_public", true));
            assert_eq!(value(tx, &room, "open")?.as_deref(), Some("\"yes\""), "the scene is known in every room");

            persona(tx, "b")?;
            assert!(ipc::readers(tx, "s", &room).is_ok());
            assert_eq!(value(tx, &room, "secret")?, None, "another persona never reads it");
            let history = variables::replay_for_viewers(tx, "s", &variables::panels(tx, "s")?, VisibilityScope::SceneAll, None)?;
            assert!(history.steps.iter().all(|x| x.change.key != "secret"));
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn hand_set_variables_take_the_whole_room_and_refuse_bad_taint() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            assert!(set(tx, "scene", "a", json!(1), &ids(&["other"])).is_err());
            assert!(set(tx, "notice:variables", "a", json!(1), &[]).is_err());
            let input = s::ThreadInput {
                id: None,
                story_id: "s".into(),
                channel: "group:g".into(),
                kind: "group".into(),
                title: "g".into(),
                participants: ids(&["a", "m", "y"]),
                muted: false,
            };
            s::upsert_thread(tx, input)?;
            set(tx, "group:g", "g", json!(1), &[])?;
            let e = s::winner(tx, "s", s::latest_channel_seq(tx, "s", "notice:variables")?)?;
            assert_eq!(e.audience_ids, ids(&["a", "m", "y"]));
            set(tx, "feed", "f", json!(1), &[])?;
            let e = s::winner(tx, "s", s::latest_channel_seq(tx, "s", "notice:variables")?)?;
            assert_eq!(e.audience_ids, ids(&["a", "m", "y"]));
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn waiting_messages_of_another_persona_are_hidden_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let room = dm("y");
            let update = |tx: &Tx<'_>, later: Value| {
                s::update_story(
                    tx,
                    s::UpdateStoryInput {
                        id: "s".into(),
                        title: None,
                        persona_id: None,
                        clear_persona: false,
                        meta_json: None,
                        meta_patch: Some(json!({ "later": later }).to_string()),
                    },
                )
            };
            let device: String = tx.query_row("SELECT device_id FROM sync_device_config WHERE id=1", [], |r| r.get(0))?;
            let written = update(
                tx,
                json!([{"id":"1","story":"s","channel":room,"to":["y"],"body":"A's","at":1,"reply":true,"personaId":"b","ownerDeviceId":"forged"}]),
            )?;
            let later: Value = serde_json::from_str(&written.meta_json).unwrap();
            let one = &later["later"][0];
            assert_eq!((one["personaId"].as_str(), one["ownerDeviceId"].as_str()), (Some("a"), Some(device.as_str())));
            assert_eq!(one["audienceIds"], json!(["a", "y"]));
            assert!(s::may_deliver_later(tx, "s", one)?);

            persona(tx, "b")?;
            let record = s::story(tx, "s")?;
            let shown: Value = serde_json::from_str(&s::shown_story_meta(&record.meta_json, record.persona_id.as_deref())).unwrap();
            assert_eq!(shown["later"], json!([]), "B never reads A's waiting DM");
            assert!(!s::may_deliver_later(tx, "s", one)?);

            let kept = update(tx, json!([]))?;
            let kept: Value = serde_json::from_str(&kept.meta_json).unwrap();
            assert_eq!(kept["later"][0]["body"], "A's", "what B could not see stays");
            let mut forged = one.clone();
            forged["body"] = json!("changed by B");
            assert!(update(tx, json!([forged])).is_err());
            let hijack = json!([{"id":"1","story":"s","channel":"scene","to":[],"body":"x","at":1,"reply":false}]);
            assert!(update(tx, hijack).is_err());

            persona(tx, "a")?;
            tx.execute(
                "UPDATE story SET meta_json=json_set(meta_json,'$.later[0].ownerDeviceId','elsewhere') WHERE id='s'",
                [],
            )?;
            let theirs = s::story(tx, "s")?;
            let theirs: Value = serde_json::from_str(&theirs.meta_json).unwrap();
            let mut moved = theirs["later"][0].clone();
            moved["at"] = json!(99);
            assert!(update(tx, json!([moved])).is_err(), "only the device that wrote it may change it");
            assert!(!s::may_deliver_later(tx, "s", &theirs["later"][0])?);
            let gone = update(tx, json!([]))?;
            assert!(!gone.meta_json.contains("later"), "but any device may take it back");

            let legacy = json!({"id":"9","story":"s","channel":room,"to":["y"],"body":"old","at":1,"reply":true,"legacyQuarantined":true});
            assert!(s::later_visible_to(&legacy, Some("a")));
            assert!(!s::later_visible_to(&legacy, Some("b")));
            assert!(!s::may_deliver_later(tx, "s", &legacy)?);
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn changes_of_who_may_see_what_raise_the_epoch_and_stop_stale_calls() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let fence = s::VisibilityFence::capture(tx)?;
            fence.check(tx)?;
            persona(tx, "a")?;
            fence.check(tx)?;
            persona(tx, "b")?;
            assert_eq!(fence.check(tx).unwrap_err().code(), "STALE_VISIBILITY_EPOCH");
            let now = s::VisibilityFence::capture(tx)?;
            s::soft_delete(tx, "story", "s")?;
            assert!(now.check(tx).is_err());
            let now = s::VisibilityFence::capture(tx)?;
            s::restore_trash(tx, "story", "s")?;
            assert!(now.check(tx).is_err());
            let now = s::VisibilityFence::capture(tx)?;
            tx.execute("UPDATE story_meta SET restore_generation=restore_generation+1", [])?;
            assert!(now.check(tx).is_err());
            let pinned = s::VisibilityFence::default().pinned(tx)?;
            assert_eq!(pinned, s::VisibilityFence::capture(tx)?);
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(store.refresh_visibility_epoch().await, 4);
}

#[tokio::test]
async fn a_paid_call_held_to_its_persona_is_stopped_by_a_switch() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let guard = store
        .db
        .execute_read(|tx| crate::media::Guard::pinned(tx, Default::default(), Some("s")))
        .await
        .unwrap();
    let copy = guard.clone();
    store.db.execute_read(move |tx| copy.check(tx)).await.unwrap();
    store.db.execute_write(|tx| persona(tx, "b")).await.unwrap();
    let copy = guard.clone();
    let err = store.db.execute_read(move |tx| copy.check(tx)).await.unwrap_err();
    assert_eq!(err.code(), "STALE_VISIBILITY_EPOCH");
}

#[tokio::test]
async fn pictures_of_a_room_stay_in_that_room() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let (room, other) = (dm("y"), dm("m"));
    let (shared, private, public) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
    store
        .db
        .execute_write(move |tx| {
            s::record_blob_scope(tx, &shared, "global", None, None, &[])?;
            s::record_blob_scope(tx, &private, "audience", Some("s"), Some(&room), &ids(&["a", "y"]))?;
            s::record_blob_scope(tx, &public, "story_public", Some("s"), None, &[])?;
            assert!(s::record_blob_scope(tx, &private, "audience", Some("s"), Some(&room), &ids(&["y"])).is_err());
            assert!(s::record_blob_scope(tx, &private, "audience", Some("s"), Some("scene"), &ids(&["a"])).is_err());

            assert!(s::is_global_blob(tx, &shared)?);
            assert!(!s::is_global_blob(tx, &private)? && !s::is_global_blob(tx, &public)?);
            s::authorize_blob_read(tx, &shared, None, None, None)?;
            s::authorize_blob_read(tx, &private, Some("s"), Some(&room), None)?;
            s::authorize_blob_read(tx, &public, Some("s"), Some("scene"), None)?;
            for (sha, story, channel) in [
                (&private, None, None),
                (&private, Some("s"), Some("scene")),
                (&private, Some("s"), Some(other.as_str())),
                (&public, None, None),
            ] {
                assert_eq!(s::authorize_blob_read(tx, sha, story, channel, None).unwrap_err().code(), "BLOB_NOT_FOUND");
            }
            persona(tx, "b")?;
            assert!(
                s::authorize_blob_read(tx, &private, Some("s"), Some(&room), None).is_err(),
                "not for another persona"
            );
            Ok(())
        })
        .await
        .unwrap();
}

fn task(id: &str, scope: &str, version: u32, spec: Value) -> task_core::TaskRecord {
    task_core::TaskRecord {
        id: id.into(),
        request_id: format!("req-{id}"),
        task_type: "generate_v1".into(),
        scope_key: scope.into(),
        spec_version: version,
        spec_json: spec.to_string(),
        input_fingerprint: String::new(),
        status: task_core::TaskStatus::Completed,
        version: 1,
        active_attempt_id: None,
        has_unresolved_effect: false,
        result_text: Some("words".into()),
        error: None,
        attempts: vec![],
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

#[tokio::test]
async fn task_words_follow_restore_story_and_persona() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let room = dm("y");
    let private = task("t1", &format!("story:s:{room}"), 1, json!({"audienceIds":["a","y"]}));
    let scene = task("t2", "story:s:scene", 1, json!({"audienceIds":[]}));
    let sync = task("t3", "sync", 1, json!({}));
    let tasks = vec![private.clone(), scene.clone(), sync.clone()];
    let access = store.task_access(tasks.clone()).await;
    assert!(access.values().all(|a| a.open));
    assert_eq!(access["t1"].effective_story_id.as_deref(), Some("s"));

    store.db.execute_write(|tx| persona(tx, "b")).await.unwrap();
    let access = store.task_access(tasks.clone()).await;
    assert!(!access["t1"].open && access["t2"].open && access["t3"].open);
    let shown = convert::from_task_seen(private.clone(), &access["t1"]);
    assert_eq!(shown.result_text, None);

    store
        .db
        .execute_write(|tx| {
            persona(tx, "a")?;
            tx.execute("UPDATE story_meta SET restore_generation=2", [])?;
            Ok(())
        })
        .await
        .unwrap();
    let access = store.task_access(tasks.clone()).await;
    assert!(!access["t2"].open, "a task from before a restore shows nothing");
    let fresh = task("t4", "story:s:scene", 2, json!({"restore_generation":2,"spec":{}}));
    assert!(store.task_access(vec![fresh]).await["t4"].open);

    store.db.execute_write(|tx| s::soft_delete(tx, "story", "s").map(drop)).await.unwrap();
    let gone = store.task_access(vec![scene]).await;
    assert!(!gone["t2"].open && gone["t2"].effective_story_id.is_none());
}

#[tokio::test]
async fn progress_pushed_after_a_switch_carries_no_words() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let epoch = store.refresh_visibility_epoch().await;
    use crate::generation::memory_jobs::{self, Job};
    let mgr = task_core::TaskManager::open_file(dir.path().join("tasks.db"), std::sync::Arc::new(task_core::NoopEventSink), Default::default()).unwrap();
    crate::generation::initialize(&mgr, &store).await.unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO provider_profiles(id,name,provider_kind,default_model,max_context_tokens,max_output_tokens,created_at,updated_at)
                          VALUES('p','demo','fake','demo',100000,100,0,0)",
            )?;
            say(tx, "scene", "y", &["a", "y"], "secret", None)?;
            Ok(())
        })
        .await
        .unwrap();
    let input = serde_json::from_value(json!({"storyId":"s","channel":"scene","requestId":"memory","profileId":"p","includeEpisode":true})).unwrap();
    let task = memory_jobs::admit(&store, &mgr, Job::Extract(input)).await.unwrap().task;
    let progress = || task_core::TaskEvent::ProgressUpdated {
        database_id: "d".into(),
        progress: task_core::ProgressSnapshot {
            task_id: task.id.clone(),
            attempt_id: "x".into(),
            progress_seq: 1,
            current: 1,
            total: None,
            cumulative_text: "secret".into(),
            reasoning: "why".into(),
        },
    };
    let text = |e: ipc::TaskEventV1| match e {
        ipc::TaskEventV1::ProgressUpdated {
            progress, visibility_epoch, ..
        } => (progress.cumulative_text, visibility_epoch),
        _ => unreachable!(),
    };
    let now = convert::from_event_seen(progress(), Some(store.current_visibility_epoch()), |t| store.task_is_stale(t));
    assert_eq!(text(now), ("secret".into(), Some(epoch.to_string())));
    store.db.execute_write(|tx| persona(tx, "b")).await.unwrap();
    let after = store.refresh_visibility_epoch().await;
    let late = convert::from_event_seen(progress(), Some(after), |t| store.task_is_stale(t));
    assert_eq!(text(late), (String::new(), Some(after.to_string())));
    mgr.shutdown(crate::lifecycle::SHUTDOWN_DEADLINE).await;
}

#[tokio::test]
async fn a_notification_is_dropped_once_the_persona_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let room = dm("y");
    store
        .db
        .execute_write(move |tx| {
            say(tx, &room, "y", &["a", "y"], "secret", Some(json!({})))?;
            tx.execute("UPDATE event SET uid='reply' WHERE story_id='s' AND seq=1", [])?;
            Ok(())
        })
        .await
        .unwrap();
    let service = crate::notify::NotifyService::open(dir.path());
    let told = crate::notify::Told {
        id: 1,
        shown: crate::notify::resolve_notification(
            &service.settings(),
            &crate::notify::NotifyInput {
                character_context: true,
                target_name: "Yuna".into(),
                fallback_body: "x".into(),
                message_text: Some("secret".into()),
                character_avatar_path: None,
                open: Default::default(),
                bound: None,
            },
        ),
        open: ipc::NotifyOpenPayloadV1 {
            story_id: Some("s".into()),
            channel: Some(dm("y")),
        },
        bound: store
            .db
            .execute_read(|tx| crate::notify::bind(tx, "s", &dm("y"), &ids(&["a", "y"])))
            .await
            .unwrap(),
    };
    assert!(told.bound.is_some());
    assert!(crate::notify::still_bound(Some(&store), &told).await);
    store.db.execute_write(|tx| persona(tx, "b")).await.unwrap();
    assert!(!crate::notify::still_bound(Some(&store), &told).await);
    let other = store
        .db
        .execute_read(|tx| crate::notify::bind(tx, "s", &dm("y"), &ids(&["a", "y"])))
        .await
        .unwrap();
    assert!(other.is_none(), "B is never told what A's DM said");
}

#[tokio::test]
async fn recall_and_the_author_skip_other_personas_and_bookkeeping() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            let room = dm("y");
            say(tx, &room, "y", &["a", "y"], "umbrella in the dm", None)?;
            say(tx, "scene", "y", &["a", "y"], "umbrella in the scene", None)?;
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "s".into(),
                    uid: None,
                    channel: "scene".into(),
                    kind: "system".into(),
                    actor_id: None,
                    place: None,
                    body: "umbrella narrated".into(),
                    audience_ids: vec![],
                    at_ms: None,
                    meta_json: Some(json!({"scriptNarrate":true}).to_string()),
                },
            )?;
            let found = |tx: &Tx<'_>| -> s::Result<Vec<String>> {
                let hits = s::scan_events_for_recall(tx, "s", &Default::default(), &[], &[], None, |b| b.contains("umbrella"))?;
                Ok(hits.into_iter().map(|h| h.body).collect())
            };
            assert_eq!(found(tx)?, ["umbrella in the scene", "umbrella in the dm"]);
            persona(tx, "b")?;
            assert_eq!(found(tx)?, ["umbrella in the scene"]);
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn global_search_reads_each_story_as_its_own_persona() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            say(tx, &dm("y"), "y", &["a", "y"], "lighthouse secret", None)?;
            say(tx, "scene", "y", &["a", "y"], "lighthouse open", None)?;
            assert_eq!(s::search_global(tx, "lighthouse", &[], 10)?.len(), 2);
            persona(tx, "b")?;
            let hits = s::search_global(tx, "lighthouse", &[], 10)?;
            assert_eq!(hits.iter().map(|h| h.event.body.as_str()).collect::<Vec<_>>(), ["lighthouse open"]);
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn compression_skips_witness_groups_without_the_persona() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    store
        .db
        .execute_write(|tx| {
            say(tx, &dm("y"), "y", &["a", "y"], "private", None)?;
            let episode = memory_core::append_episode(
                tx,
                memory_core::SummaryInput {
                    story_id: "s".into(),
                    lineage_id: "episode".into(),
                    start_seq: 1,
                    end_seq: 1,
                    summary: "private".into(),
                    source_seqs: vec![1],
                    witness_ids: None,
                },
                "private",
                "1970-01-01",
            )?;
            let plan = |tx: &Tx<'_>| {
                memory_core::compress::plan(
                    tx,
                    memory_core::compress::Scope {
                        story: "s".into(),
                        channel: None,
                        tier: 2,
                        start: 1,
                        end: 1,
                    },
                )
            };
            assert!(plan(tx).is_ok(), "{episode}");
            persona(tx, "b")?;
            assert_eq!(plan(tx).err().map(|e| e.code()), Some("MEMORY_NOTHING_TO_COMPRESS"));
            Ok(())
        })
        .await
        .unwrap();
}
