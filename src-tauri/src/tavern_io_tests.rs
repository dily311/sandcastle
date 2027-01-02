use super::*;
use serde_json::json;
use std::io::Write as _;

fn picture(format: image::ImageFormat, shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(2, 2, image::Rgb([shade, 0, 0])).write_to(&mut out, format).unwrap();
    out.into_inner()
}
fn png(shade: u8) -> Vec<u8> {
    picture(image::ImageFormat::Png, shade)
}
fn zip_at(path: &Path, files: &[(&str, &[u8])]) {
    let mut writer = ArchiveWriter::new(File::create(path).unwrap());
    for (name, bytes) in files {
        writer.add(name, bytes).unwrap();
    }
    writer.finish().unwrap().flush().unwrap();
}
async fn blocking<T: Send + 'static>(store: &StoryStore, work: impl FnOnce(&StoryStore) -> T + Send + 'static) -> T {
    let store = store.clone();
    tokio::task::spawn_blocking(move || work(&store)).await.unwrap()
}
async fn read<T: Send + 'static>(store: &StoryStore, work: impl FnOnce(&Tx<'_>) -> s::Result<T> + Send + 'static) -> T {
    store.db.execute_read(work).await.unwrap()
}
fn quiet(_: u32, _: u32) {}

#[tokio::test]
async fn zip_uses_file_stems_for_cards_with_identical_names_and_previews_folders() {
    let root = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(root.path()).unwrap();
    let path = root.path().join("characters.zip");
    let card = json!({"spec":"chara_card_v2","data":{"name":"Twin","description":"same"}}).to_string();
    zip_at(&path, &[("characters/One.json", card.as_bytes()), ("characters/Two.json", card.as_bytes())]);
    let result = blocking(&store, move |store| {
        let preview = preview_archive(store, &path)?;
        assert_eq!(preview.folders.get("characters"), Some(&2));
        assert!(preview.collisions.is_empty());
        import_archive_checked(store, &path, &preview.fingerprint, vec![], &quiet)
    })
    .await
    .unwrap();
    assert_eq!(result.counts.characters, 2);
    let mut names: Vec<_> = read(&store, |tx| s::list_people(tx, false)).await.into_iter().map(|p| p.name).collect();
    names.sort();
    assert_eq!(names, ["One", "Two"]);
}

async fn seeded(dir: &Path) -> StoryStore {
    let store = StoryStore::open_file(dir).unwrap();
    let card = t::Card {
        name: "유나".into(),
        first_mes: "안녕".into(),
        character_book: Some(t::Lorebook {
            entries: vec![t::LoreEntry {
                uid: "1".into(),
                keys: vec!["pier".into()],
                content: "Pier 7".into(),
                enabled: true,
                ..Default::default()
            }],
        }),
        ..Default::default()
    };
    let bytes = t::export_card_png(&card, Some(&png(1)), true).unwrap();
    let decoded = decode(bytes, "yuna.png", ("global", None)).unwrap();
    let expression = |label: &str, bytes: Vec<u8>| {
        let blob = stage_image(dir, &bytes).unwrap();
        (ImageSlot::Expression(label.into()), blob)
    };
    let images = vec![expression("smile", png(2)), expression("v1/smile", picture(image::ImageFormat::Jpeg, 3))];
    let (yuna, _) = commit(&store, decoded, images).await.unwrap();
    let yuna = yuna.unwrap().id;
    for (kind, name, data) in [
        ("preset", "Main", json!({"prompts":[{"identifier":"main","role":"system","content":"Stay."}]})),
        (
            "regex",
            "Clean",
            json!([{"scriptName":"a","findRegex":"/x/g","replaceString":"","placement":[2]}]),
        ),
        ("quick_reply", "Quick", json!({"name":"Quick","qrList":[{"label":"hi","message":"hello"}]})),
        ("lorebook", "Harbor", json!({"entries":{"0":{"uid":0,"key":["a"],"content":"b"}}})),
    ] {
        let decoded = decode(data.to_string().into_bytes(), name, ("global", None)).unwrap();
        assert_eq!(decoded.items[0].kind, kind);
        commit(&store, decoded, vec![]).await.unwrap();
    }
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| {
            let me = s::create_person(
                tx,
                s::CreatePersonInput {
                    id: None,
                    kind: "persona".into(),
                    name: "나".into(),
                    card_json: Some(json!({"name":"나","description":"여행자"}).to_string()),
                    meta_json: None,
                },
            )?;
            let message = |is_user, swipes: &[&str], swipe_id: usize, at_ms| t::TavernChatMessage {
                name: if is_user { "나" } else { "유나" }.into(),
                is_user,
                is_system: false,
                send_date: None,
                mes: swipes[swipe_id].to_owned(),
                swipes: swipes.iter().map(|x| x.to_string()).collect(),
                swipe_id,
                at_ms: Some(at_ms),
                reasoning: (!is_user).then(|| "늦은 까닭".into()),
                extras: vec![],
            };
            let log = t::TavernChatLog {
                header: t::TavernChatHeader {
                    user_name: "나".into(),
                    character_name: "유나".into(),
                    create_date: None,
                    chat_metadata: json!({}),
                },
                messages: vec![message(true, &["왔어"], 0, 1_000), message(false, &["", "어서 와", "늦었네"], 2, 2_000)],
            };
            let target = |story_id, channel: String| ChatTarget {
                story_id,
                title: Some("등대: 첫날?".into()),
                persona_id: me.id.clone(),
                character_id: yuna.clone(),
                channel,
            };
            let mut log = log;
            log.messages[1].swipes[0] = "안녕?".into();
            let phone = log.clone();
            let story = import_chat(tx, hook.as_ref(), log, target(None, "scene".into()))?;
            assert_eq!((story.events, story.swipes), (2, 2));
            assert_eq!(s::story(tx, &story.story_id)?.clock.effective_clock_at_ms, 2_000);
            let dm = s::canonical_pair_channel("dm", &me.id, &yuna)?;
            import_chat(tx, hook.as_ref(), phone, target(Some(story.story_id), dm))?;
            Ok(())
        })
        .await
        .unwrap();
    store
}

#[tokio::test]
async fn an_export_stops_before_it_outgrows_the_room_it_was_given() {
    let (a, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = seeded(a.path()).await;
    let zip = out.path().join("st.zip");
    let input = TavernArchiveExportInputV1 {
        dest_path: zip.to_string_lossy().into_owned(),
        person_id: None,
    };
    let left = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(1024));
    let room = |left: std::sync::Arc<std::sync::atomic::AtomicU64>| -> Grow {
        std::sync::Arc::new(move |n| {
            left.try_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |v| v.checked_sub(n))
                .is_ok()
        })
    };
    let grow = room(left.clone());
    let err = blocking(&store, move |st| export_archive(st, input, &quiet, Some(grow))).await.unwrap_err();
    assert_eq!(err.code(), "LINK_FILE_QUOTA");
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0, "nothing is left behind");

    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut file = Bounded::new(std::io::Cursor::new(Vec::new()), room(std::sync::Arc::new(10.into())), over.clone());
    file.write_all(&[1; 8]).unwrap();
    assert!(file.write_all(&[1; 3]).is_err());
    assert!(over.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(file.inner.get_ref().len(), 8);
}

#[tokio::test]
async fn everything_survives_a_trip_through_a_sillytavern_folder() {
    let (a, b, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let zip = out.path().join("st.zip");
    let store = seeded(a.path()).await;
    let input = |dest: &Path| TavernArchiveExportInputV1 {
        dest_path: dest.to_string_lossy().into_owned(),
        person_id: None,
    };
    let inside = input(&a.path().join("x.zip"));
    assert!(blocking(&store, move |st| export_archive(st, inside, &quiet, None)).await.is_err());
    let whole = input(&zip);
    let sent = blocking(&store, move |st| export_archive(st, whole, &quiet, None)).await.unwrap();
    assert_eq!(sent.warnings, [""; 0]);
    assert_eq!((sent.characters, sent.personas, sent.images, sent.chats), (1, 1, 2, 2));
    assert_eq!((sent.lorebooks, sent.presets, sent.regex_sets, sent.quick_replies), (1, 1, 1, 1));
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 1, "no temporary file is left");

    let store = StoryStore::open_file(b.path()).unwrap();
    let source = zip.clone();
    let got = blocking(&store, move |st| import_archive(st, &source, &quiet)).await.unwrap();
    assert_eq!(got.kind, TavernArchiveKindV1::UserFolder);
    assert_eq!(got.counts.warnings.len(), 1);
    assert!(got.counts.warnings[0].contains("source avatar unavailable"));
    assert_eq!((got.counts.characters, got.counts.personas, got.counts.images, got.counts.chats), (1, 1, 2, 2));
    // The character's own lorebook travels inside the card.
    assert_eq!(got.counts.lorebooks, 2);
    assert_eq!(got.created_person_ids.len(), 2);

    let people = read(&store, |tx| s::list_people(tx, false)).await;
    let yuna = people.iter().find(|p| p.name == "유나").unwrap();
    let assets = s::EntityAssets::from_meta(&yuna.meta_json);
    let labels: Vec<_> = assets.expressions.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["smile", "v1/smile"]);
    assert!(blobs::read(b.path(), &assets.avatar_blob_sha256.unwrap()).unwrap().starts_with(b"\x89PNG"));
    let me = people.iter().find(|p| p.name == "나").unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&me.card_json).unwrap()["description"], "여행자");

    let ids = got.created_story_ids;
    let bodies = read(&store, move |tx| {
        ids.iter()
            .map(|id| {
                let timeline = s::timeline(tx, id, None, &[], 10)?;
                assert_eq!(s::list_swipes(tx, id, 2)?.len(), 3);
                assert_eq!(timeline.events[1].at_ms, 2_000);
                assert_eq!(timeline.events[0].real_at_ms, 1_000);
                assert_eq!(timeline.events[1].real_at_ms, 2_000);
                Ok((timeline.story.title, timeline.events.pop_body()))
            })
            .collect::<s::Result<Vec<_>>>()
    })
    .await;
    let mut titles: Vec<_> = bodies.iter().map(|(title, _)| title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["등대_ 첫날_", "등대_ 첫날_ - dm"]);
    assert!(bodies.iter().all(|(_, body)| body == "늦었네"));
}
trait PopBody {
    fn pop_body(self) -> String;
}
impl PopBody for Vec<s::EventRecord> {
    fn pop_body(mut self) -> String {
        self.pop().unwrap().body
    }
}

#[tokio::test]
async fn reasoning_always_goes_along_with_a_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let log = read(&store, |tx| {
        let story = s::list_stories(tx, false)?.remove(0);
        chat_log(tx, &story, s::timeline(tx, &story.id, Some("scene"), &[], 10)?.events, true)
    })
    .await;
    let back = t::parse_chat_jsonl(t::export_chat_jsonl(&log).unwrap().as_bytes()).unwrap();
    let thoughts: Vec<_> = back.messages.iter().map(|m| m.reasoning.as_deref()).collect();
    assert_eq!(thoughts, [None, Some("늦은 까닭")]);
}

#[tokio::test]
async fn one_character_travels_as_charx() {
    let (a, b, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let path = out.path().join("yuna.charx");
    let store = seeded(a.path()).await;
    let person = read(&store, |tx| s::list_people(tx, false))
        .await
        .into_iter()
        .find(|p| p.name == "유나")
        .unwrap();
    let input = TavernArchiveExportInputV1 {
        dest_path: path.to_string_lossy().into_owned(),
        person_id: Some(person.id),
    };
    assert_eq!(blocking(&store, move |st| export_archive(st, input, &quiet, None)).await.unwrap().images, 3);

    let store = StoryStore::open_file(b.path()).unwrap();
    let got = blocking(&store, move |st| import_archive(st, &path, &quiet)).await.unwrap();
    assert_eq!((got.kind, got.counts.images, got.counts.lorebooks), (TavernArchiveKindV1::Charx, 3, 1));
    let id = got.created_person_ids[0].clone();
    let copy = read(&store, move |tx| s::person(tx, &id)).await;
    assert_eq!(s::EntityAssets::from_meta(&copy.meta_json), s::EntityAssets::from_meta(&person.meta_json));
}

#[tokio::test]
async fn image_packs_merge_or_replace_and_leave_the_avatar_alone() {
    let (a, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = seeded(a.path()).await;
    let person = read(&store, |tx| s::list_people(tx, false))
        .await
        .into_iter()
        .find(|p| p.name == "유나")
        .unwrap();
    let avatar = s::EntityAssets::from_meta(&person.meta_json).avatar_blob_sha256;
    let zip = out.path().join("pack.zip");
    zip_at(
        &zip,
        &[
            ("pack/smile.png", &png(9)),
            ("pack/cry.webp", &png(8)),
            ("pack/fake.png", b"text"),
            ("pack/a.txt", b"x"),
        ],
    );
    for (replace_all, expected) in [(false, vec!["cry", "smile", "v1/smile"]), (true, vec!["cry", "smile"])] {
        let input = AssetImportZipInputV1 {
            target_kind: AssetTargetKindV1::Person,
            target_id: person.id.clone(),
            source_path: zip.to_string_lossy().into_owned(),
            replace_all,
        };
        let got = blocking(&store, move |st| import_images(st, input, &quiet)).await.unwrap();
        assert_eq!(got.labels, ["smile", "cry"]);
        assert_eq!(got.skipped, ["pack/fake.png"]);
        let id = person.id.clone();
        let now = s::EntityAssets::from_meta(&read(&store, move |tx| s::person(tx, &id)).await.meta_json);
        assert_eq!(now.avatar_blob_sha256, avatar);
        let labels: Vec<_> = now.expressions.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, expected);
        let smile = now.expressions.iter().find(|(l, _)| l == "smile").unwrap();
        assert_eq!(blobs::read(a.path(), &smile.1).unwrap(), png(9));
    }
}

#[tokio::test]
async fn one_broken_file_does_not_stop_a_folder_import() {
    let (a, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let zip = out.path().join("st.zip");
    let card = json!({"spec":"chara_card_v2","data":{"name":"A"}}).to_string();
    let chat = "{\"user_name\":\"Me\",\"character_name\":\"A\"}\n{\"name\":\"Me\",\"is_user\":true,\"mes\":\"hi\",\"send_date\":\"May 1, 2024 1:05pm\"}";
    zip_at(
        &zip,
        &[
            ("characters/A.json", card.as_bytes()),
            ("characters/broken.png", b"nope"),
            ("chats/A/one.jsonl", chat.as_bytes()),
            ("chats/A/two.jsonl", chat.as_bytes()),
            ("chats/Nobody/x.jsonl", chat.as_bytes()),
            ("backgrounds/night.png", &png(1)),
        ],
    );
    let store = StoryStore::open_file(a.path()).unwrap();
    let got = blocking(&store, move |st| import_archive(st, &zip, &quiet)).await.unwrap().counts;
    assert_eq!(
        (got.characters, got.chats, got.personas),
        (2, 3, 1),
        "all chats survive; missing card gets a placeholder and chats share the source persona"
    );
    assert!(got.warnings.iter().any(|w| w.contains("missing character")));
    assert!(got.warnings.iter().any(|w| w.contains("missing persona")));
    let plain = out.path().join("plain.zip");
    zip_at(&plain, &[("readme.txt", b"x")]);
    assert_eq!(
        blocking(&store, move |st| import_archive(st, &plain, &quiet)).await.unwrap_err().code(),
        "TAVERN_PARSE_ERROR"
    );
}

#[tokio::test]
async fn preset_regex_round_trips_through_checked_archive_into_fresh_store() {
    let (a, b, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let source = StoryStore::open_file(a.path()).unwrap();
    for (name, enabled) in [("A", true), ("Off", false)] {
        let raw = json!({"prompts":[],"extensions":{"regex_scripts":[{"findRegex":"우편함","replaceString":"우편함!","placement":[2],"markdownOnly":true}],"sandcastle":{"regexEnabled":enabled}}});
        let decoded = decode(raw.to_string().into_bytes(), name, ("global", None)).unwrap();
        commit(&source, decoded, vec![]).await.unwrap();
    }
    let zip = out.path().join("presets.zip");
    let input = TavernArchiveExportInputV1 {
        dest_path: zip.to_string_lossy().into_owned(),
        person_id: None,
    };
    let sent = blocking(&source, move |st| export_archive(st, input, &quiet, None)).await.unwrap();
    assert_eq!((sent.presets, sent.regex_sets), (2, 0));
    let fresh = StoryStore::open_file(b.path()).unwrap();
    let got = blocking(&fresh, move |st| {
        let preview = preview_archive(st, &zip)?;
        assert!(preview.collisions.is_empty());
        import_archive_checked(st, &zip, &preview.fingerprint, vec![], &quiet)
    })
    .await
    .unwrap();
    assert_eq!((got.counts.presets, got.counts.regex_sets), (2, 0));
    assert!(got.created_regex_item_ids.is_empty());
    let items = read(&fresh, |tx| s::library_list(tx, None, false)).await;
    assert_eq!(items.len(), 2);
    for item in items {
        let data: Value = serde_json::from_str(&item.data_json).unwrap();
        assert_eq!(data["regexEnabled"], true);
        assert_eq!(data["regexScripts"][0]["replaceString"], "우편함!");
        assert_eq!(data["regexScripts"][0]["markdownOnly"], true);
    }
}

#[tokio::test]
async fn archive_import_reports_only_standalone_regex_items() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let scripts = json!([{"scriptName":"Meter","findRegex":"HP:([0-9]+)","replaceString":"HP $1","markdownOnly":true}]);
    let card = json!({"spec":"chara_card_v2","data":{"name":"A","extensions":{"regex_scripts":scripts}}}).to_string();
    let charx = dir.path().join("a.charx");
    zip_at(&charx, &[("card.json", card.as_bytes())]);
    let first = blocking(&store, move |st| import_archive(st, &charx, &quiet)).await.unwrap();
    assert_eq!(first.created_regex_item_ids.len(), 1);
    let zip = dir.path().join("all.zip");
    zip_at(
        &zip,
        &[
            ("characters/A.json", card.as_bytes()),
            (
                "OpenAI Settings/Main.json",
                json!({"prompts":[],"regex_scripts":scripts}).to_string().as_bytes(),
            ),
            ("regex/Meter.json", scripts.to_string().as_bytes()),
            ("settings.json", json!({"extension_settings":{"regex":scripts}}).to_string().as_bytes()),
        ],
    );
    let all = blocking(&store, move |st| import_archive(st, &zip, &quiet)).await.unwrap();
    assert_eq!(all.created_regex_item_ids.len(), 3, "{all:?}");
    assert_eq!(all.counts.regex_sets, 3);
    let presets = read(&store, |tx| s::library_list(tx, Some("preset"), false)).await;
    let saved: serde_json::Value = serde_json::from_str(&presets[0].data_json).unwrap();
    assert_eq!(saved["regexScripts"][0]["scriptName"], "Meter");
    assert_eq!(saved["regexEnabled"], true);
    let ids: HashSet<_> = first.created_regex_item_ids.into_iter().chain(all.created_regex_item_ids).collect();
    let items = read(&store, |tx| s::library_list(tx, Some("regex"), false)).await;
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|item| ids.contains(&item.id)));
    assert_eq!(items.iter().filter(|item| item.scope == "character").count(), 2);
}

/// Exports a story, lets `elsewhere` change the lines as another app would, and imports it again.
async fn there_and_back(store: &StoryStore, story: &str, elsewhere: impl FnOnce(&mut Vec<serde_json::Value>)) -> String {
    let id = story.to_owned();
    let log = read(store, move |tx| {
        let record = s::story(tx, &id)?;
        chat_log(tx, &record, s::timeline(tx, &id, Some("scene"), &[], 50)?.events, true)
    })
    .await;
    let text = t::export_chat_jsonl(&log).unwrap();
    let mut lines: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    elsewhere(&mut lines);
    let text = lines.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    let log = t::parse_chat_jsonl(text.as_bytes()).unwrap();
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| {
            let people = s::list_people(tx, false)?;
            let of = |name: &str| people.iter().find(|p| p.name == name).unwrap().id.clone();
            let target = ChatTarget {
                story_id: None,
                title: Some("돌아온 이야기".into()),
                persona_id: of("나"),
                character_id: of("유나"),
                channel: "scene".into(),
            };
            Ok(import_chat(tx, hook.as_ref(), log, target)?.story_id)
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn a_game_comes_back_from_sillytavern_with_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let store = seeded(dir.path()).await;
    let hook = store.hook.clone();
    let story = store
        .db
        .execute_write(move |tx| {
            let id = s::list_stories(tx, false)?.remove(0).id;
            let game = json!({"version": 1, "futureKey": {"kept": true}, "backgrounds": {"카페": {"blobSha256": "a".repeat(64), "label": "낮"}}, "variables": [
                {"key": "호감도", "type": "number", "initial": "10", "min": 0, "max": 100, "visibility": "witnesses"},
                {"key": "지갑", "type": "text", "initial": "3만원", "visibility": "private", "ownerPersonId": "someone-gone"},
            ]});
            let meta = json!({"game": game, "tavernRaw": {"other_extension": {"a": 1}}, "memo": "내 메모"});
            tx.execute("UPDATE story SET meta_json=? WHERE id=?", (meta.to_string(), &id))?;
            s::mutate_event(tx, hook.as_ref(), &id, 2, s::EventMutation::EditBody("늦었네 {{addvar::호감도::5}}".into()))?;
            let e = s::winner(tx, &id, 2)?;
            let shown = s::list_swipes(tx, &id, 2)?.into_iter().find(|x| x.is_active).unwrap().swipe_index;
            let hash = crate::script_runtime::body_sha256(&e.body);
            let stage = json!({"version": 1, "textHash": hash, "swipe": shown, "cues": [{"textOffset": 0, "transition": "cut", "locked": true}]});
            crate::game::set_stage(tx, hook.as_ref(), &id, 2, shown, &hash, Some(stage))?;
            Ok(id)
        })
        .await
        .unwrap();
    let back = there_and_back(&store, &story, |lines| {
        let head = &mut lines[0]["chat_metadata"];
        assert_eq!(head["variables"], json!({"호감도": "15", "지갑": "3만원"}));
        assert!(!lines[0].to_string().contains("내 메모"));
        let head = &mut lines[0]["chat_metadata"];
        head["variables"]["호감도"] = json!("42");
        head["variables"]["새 값"] = json!(7);
        head["variables"]["a::b"] = json!("never");
        assert!(!lines[2]["mes"].as_str().unwrap().contains("addvar"));
        lines[2]["extra"]["theirs"] = json!("kept");
        lines.push(json!({"name": "나", "is_user": true, "mes": "거기서 쓴 말"}));
    })
    .await;
    let id = back.clone();
    read(&store, move |tx| {
        let record = s::story(tx, &id)?;
        let meta: serde_json::Value = serde_json::from_str(&record.meta_json).unwrap();
        assert_eq!(meta["game"]["futureKey"]["kept"], true);
        assert_eq!(meta["game"]["backgrounds"], json!({}), "a picture this device does not have is left out");
        assert_eq!(
            meta["game"]["variables"].as_array().unwrap().len(),
            1,
            "private variable with an unknown owner must not be assigned to the new persona"
        );
        assert!(meta["tavernUnavailableRefs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["kind"] == "game-private-owner"));
        let now = crate::variables::compute(tx, &id, &[], None, None)?;
        let value = |key: &str| now.state.get(key).map(|v| t::text(&v));
        assert_eq!([value("호감도"), value("지갑"), value("새 값")], [Some("42".into()), None, Some("7".into())]);
        assert_eq!(value("a::b"), None);
        let yuna = record.persona_id.iter().cloned().chain(s::non_persona_cast(tx, &id)?).collect::<Vec<_>>();
        assert!(now.hidden_from(&yuna).contains("호감도"), "nobody saw it change there");
        let events = s::timeline(tx, &id, Some("scene"), &[], 50)?.events;
        assert_eq!(events.last().unwrap().body, "거기서 쓴 말");
        let shown = s::list_swipes(tx, &id, 2)?.into_iter().find(|x| x.is_active).unwrap().swipe_index;
        assert!(crate::game::StageDirection::of(&events[1], shown).unwrap().cues[0].locked);
        Ok(())
    })
    .await;
    // What the others wrote goes out again, and staging for words that changed there is dropped.
    let again = there_and_back(&store, &back, |lines| {
        assert_eq!(lines[0]["chat_metadata"]["other_extension"]["a"], 1);
        assert_eq!(lines[2]["extra"]["theirs"], "kept");
        lines[2]["mes"] = json!("다르게 고친 말");
        lines[2].as_object_mut().unwrap().remove("swipes");
    })
    .await;
    read(&store, move |tx| {
        let e = s::winner(tx, &again, 2)?;
        assert_eq!((e.body.as_str(), crate::game::StageDirection::of(&e, 0).is_none()), ("다르게 고친 말", true));
        Ok(())
    })
    .await;
}

#[test]
fn a_rewritten_introduction_goes_out_with_the_card() {
    let person = |meta: serde_json::Value| s::PersonRecord {
        id: "y".into(),
        kind: "character".into(),
        name: "Yuna".into(),
        card_json: json!({"description":"lives in a lighthouse","creator_notes":"old"}).to_string(),
        meta_json: meta.to_string(),
        deleted_at_ms: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    };
    assert_eq!(card_of(&person(json!({"creator_notes":"<b>new</b>"})), &[]).creator_notes, "<b>new</b>");
    assert_eq!(card_of(&person(json!({})), &[]).creator_notes, "old");
}

#[tokio::test]
async fn standalone_preview_and_overwrite_preserve_existing_identity_and_local_data() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let card = |description: &str| {
        decode(
            json!({"name":"Aria","description":description,"first_mes":"Hi"}).to_string().into_bytes(),
            "aria.json",
            ("global", None),
        )
        .unwrap()
    };
    let (old, _) = commit(&store, card("old"), vec![]).await.unwrap();
    let old = old.unwrap();
    let id = old.id.clone();
    store
        .db
        .execute_write(move |tx| {
            s::update_person(
                tx,
                s::UpdatePersonInput {
                    id: id.clone(),
                    name: None,
                    card_json: None,
                    meta_json: Some(json!({"favorite":true,"userProperties":{"tags":["synthetic_private"],"documents":[],"fields":[]}}).to_string()),
                },
            )?;
            s::library_upsert(
                tx,
                s::LibraryInput {
                    id: None,
                    kind: "lorebook".into(),
                    name: "Local notes".into(),
                    scope: "character".into(),
                    scope_id: Some(id),
                    enabled: true,
                    sort_order: 0,
                    data_json: "{}".into(),
                    raw_json: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let (other, _) = commit(&store, card("other"), vec![]).await.unwrap();
    let matches = read(&store, move |tx| conflicts(tx, &card("new"))).await;
    assert_eq!(matches.len(), 2);
    let selected = matches.into_iter().find(|x| x.id == old.id).unwrap();
    let (made, _) = commit_with_overwrite(&store, card("new"), vec![], Some(selected.clone())).await.unwrap();
    let made = made.unwrap();
    assert_eq!(made.id, old.id);
    assert_eq!(serde_json::from_str::<Value>(&made.card_json).unwrap()["description"], "new");
    assert_eq!(serde_json::from_str::<Value>(&made.meta_json).unwrap()["favorite"], true);
    assert_eq!(
        serde_json::from_str::<Value>(&made.meta_json).unwrap()["userProperties"]["tags"],
        json!(["synthetic_private"])
    );
    let other_id = other.unwrap().id;
    let (people, items) = read(&store, move |tx| Ok((s::list_people(tx, false)?, s::library_list(tx, None, false)?))).await;
    assert_eq!(people.len(), 2);
    assert!(people.iter().any(|p| p.id == other_id && p.card_json.contains("other")));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].scope_id.as_deref(), Some(old.id.as_str()));
    assert!(commit_with_overwrite(
        &store,
        decode(
            json!({"name":"Different","first_mes":"Hi"}).to_string().into_bytes(),
            "aria.json",
            ("global", None)
        )
        .unwrap(),
        vec![],
        Some(selected)
    )
    .await
    .is_err());
}

#[tokio::test]
async fn standalone_library_preview_matches_kind_scope_and_preserves_id() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let book = |content: &str| {
        decode(
            json!({"entries":{"0":{"uid":0,"key":["a"],"content":content}}}).to_string().into_bytes(),
            "same.json",
            ("global", None),
        )
        .unwrap()
    };
    let (_, rows) = commit(&store, book("old"), vec![]).await.unwrap();
    let id = rows[0].id.clone();
    let regex = decode(
        json!([{"scriptName":"Different","findRegex":"x","replaceString":"y","placement":[2]}])
            .to_string()
            .into_bytes(),
        "same.json",
        ("global", None),
    )
    .unwrap();
    commit(&store, regex, vec![]).await.unwrap();
    let matches = read(&store, move |tx| conflicts(tx, &book("new"))).await;
    assert_eq!(matches.len(), 1);
    let (_, rows) = commit_with_overwrite(&store, book("new"), vec![], Some(matches[0].clone())).await.unwrap();
    assert_eq!(rows[0].id, id);
    assert!(rows[0].data_json.contains("new"));
    assert_eq!(read(&store, move |tx| s::library_list(tx, None, false)).await.len(), 2);
}

#[tokio::test]
async fn checked_archive_previews_all_collisions_and_only_adds_or_skips_chats() {
    let root = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(data.path()).unwrap();
    let zip = root.path().join("test.zip");
    let card = json!({"spec":"chara_card_v2","data":{"name":"Aria","description":"old card"}}).to_string();
    let book = json!({"entries":{"0":{"uid":0,"key":["a"],"content":"old lore"}}}).to_string();
    let chat = "{\"user_name\":\"Me\",\"character_name\":\"Aria\"}\n{\"name\":\"Me\",\"is_user\":true,\"mes\":\"old chat\"}";
    zip_at(
        &zip,
        &[
            ("characters/Aria.json", card.as_bytes()),
            ("worlds/Book.json", book.as_bytes()),
            ("chats/Aria/Talk.jsonl", chat.as_bytes()),
        ],
    );
    let initial = blocking(&store, {
        let zip = zip.clone();
        move |st| import_archive(st, &zip, &quiet)
    })
    .await
    .unwrap();
    let old_person = initial.created_person_ids[0].clone();
    let old_story = initial.created_story_ids[0].clone();
    let before = read(&store, |tx| {
        Ok((
            s::list_people(tx, false)?,
            s::library_list(tx, None, false)?
                .into_iter()
                .map(|i| (i.id, i.data_json, i.raw_json, i.updated_at))
                .collect::<Vec<_>>(),
            s::list_stories(tx, false)?,
        ))
    })
    .await;
    let card = json!({"spec":"chara_card_v2","data":{"name":"Aria","description":"new card"}}).to_string();
    let book = json!({"entries":{"0":{"uid":0,"key":["a"],"content":"new lore"}}}).to_string();
    let chat = "{\"user_name\":\"Me\",\"character_name\":\"Aria\"}\n{\"name\":\"Me\",\"is_user\":true,\"mes\":\"new chat\"}";
    zip_at(
        &zip,
        &[
            ("characters/Aria.json", card.as_bytes()),
            ("worlds/Book.json", book.as_bytes()),
            ("chats/Aria/Talk.jsonl", chat.as_bytes()),
        ],
    );
    let preview = blocking(&store, {
        let zip = zip.clone();
        move |st| preview_archive(st, &zip)
    })
    .await
    .unwrap();
    assert_eq!(preview.collisions.len(), 4);
    let fallback = preview.collisions.iter().find(|row| row.kind == "persona_fallback").unwrap();
    assert_eq!(fallback.matches.len(), 1);
    assert_eq!(fallback.name, "Me");
    assert!(fallback.matches[0].name.contains("missing persona"));
    let after = read(&store, |tx| {
        Ok((
            s::list_people(tx, false)?,
            s::library_list(tx, None, false)?
                .into_iter()
                .map(|i| (i.id, i.data_json, i.raw_json, i.updated_at))
                .collect::<Vec<_>>(),
            s::list_stories(tx, false)?,
        ))
    })
    .await;
    assert_eq!(before, after);
    let mut decisions: Vec<_> = preview
        .collisions
        .iter()
        .map(|row| TavernArchiveDecisionV1 {
            key: row.key.clone(),
            action: match row.kind.as_str() {
                "chat" => TavernArchiveActionV1::AddNew,
                "persona_fallback" => TavernArchiveActionV1::Reuse,
                _ => TavernArchiveActionV1::Overwrite,
            },
            target: if row.kind == "chat" { None } else { row.matches.first().cloned() },
        })
        .collect();
    let mut invalid = decisions.clone();
    let row = preview.collisions.iter().find(|r| r.kind == "chat").unwrap();
    let chat_decision = invalid.iter_mut().find(|d| d.key == row.key).unwrap();
    chat_decision.action = TavernArchiveActionV1::Overwrite;
    chat_decision.target = row.matches.first().cloned();
    chat_decision.target.as_mut().unwrap().chat_replace_token = None;
    let error = blocking(&store, {
        let zip = zip.clone();
        let hash = preview.fingerprint.clone();
        move |st| import_archive_checked(st, &zip, &hash, invalid, &quiet)
    })
    .await;
    assert!(error.is_err());
    assert_eq!(
        read(&store, |tx| Ok((
            s::list_people(tx, false)?,
            s::library_list(tx, None, false)?
                .into_iter()
                .map(|i| (i.id, i.data_json, i.raw_json, i.updated_at))
                .collect::<Vec<_>>(),
            s::list_stories(tx, false)?
        )))
        .await,
        before
    );
    let got = blocking(&store, {
        let zip = zip.clone();
        let hash = preview.fingerprint.clone();
        let decisions = decisions.clone();
        move |st| import_archive_checked(st, &zip, &hash, decisions, &quiet)
    })
    .await
    .unwrap();
    assert_eq!(got.created_person_ids, std::slice::from_ref(&old_person));
    assert_eq!(got.created_story_ids.len(), 1);
    assert_ne!(got.created_story_ids[0], old_story);
    let people = read(&store, |tx| s::list_people(tx, false)).await;
    assert_eq!(people.len(), before.0.len());
    assert!(people.iter().any(|p| p.id == old_person && p.card_json.contains("new card")));
    let items = read(&store, |tx| s::library_list(tx, None, false)).await;
    assert_eq!(items[0].id, before.1[0].0);
    assert!(items[0].data_json.contains("new lore"));
    let stories = read(&store, |tx| s::list_stories(tx, false)).await;
    assert_eq!(stories.len(), 2);
    assert!(stories.iter().any(|st| st.id == old_story));
    // A skipped chat never appends to either existing story.
    let preview = blocking(&store, {
        let zip = zip.clone();
        move |st| preview_archive(st, &zip)
    })
    .await
    .unwrap();
    decisions = preview
        .collisions
        .iter()
        .map(|r| TavernArchiveDecisionV1 {
            key: r.key.clone(),
            action: TavernArchiveActionV1::Skip,
            target: None,
        })
        .collect();
    let got = blocking(&store, move |st| import_archive_checked(st, &zip, &preview.fingerprint, decisions, &quiet))
        .await
        .unwrap();
    assert_eq!(got.counts.chats, 0);
    assert_eq!(read(&store, |tx| s::list_stories(tx, false)).await.len(), 2);
}

#[tokio::test]
async fn checked_charx_skip_and_overwrite_preserve_identity() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(data.path()).unwrap();
    let path = dir.path().join("card.charx");
    let old = json!({"spec":"chara_card_v2","data":{"name":"Same","description":"old"}}).to_string();
    zip_at(&path, &[("card.json", old.as_bytes())]);
    let made = blocking(&store, {
        let path = path.clone();
        move |st| import_archive(st, &path, &quiet)
    })
    .await
    .unwrap();
    let id = made.created_person_ids[0].clone();
    let new = json!({"spec":"chara_card_v2","data":{"name":"Same","description":"new"}}).to_string();
    zip_at(&path, &[("card.json", new.as_bytes())]);
    let preview = blocking(&store, {
        let path = path.clone();
        move |st| preview_archive(st, &path)
    })
    .await
    .unwrap();
    assert_eq!(preview.collisions.len(), 1);
    let row = &preview.collisions[0];
    let skip = vec![TavernArchiveDecisionV1 {
        key: row.key.clone(),
        action: TavernArchiveActionV1::Skip,
        target: None,
    }];
    let got = blocking(&store, {
        let path = path.clone();
        let hash = preview.fingerprint.clone();
        move |st| import_archive_checked(st, &path, &hash, skip, &quiet)
    })
    .await
    .unwrap();
    assert_eq!(got.counts.characters, 0);
    assert!(read(&store, {
        let id = id.clone();
        move |tx| s::person(tx, &id)
    })
    .await
    .card_json
    .contains("old"));
    let overwrite = vec![TavernArchiveDecisionV1 {
        key: row.key.clone(),
        action: TavernArchiveActionV1::Overwrite,
        target: row.matches.first().cloned(),
    }];
    let got = blocking(&store, move |st| import_archive_checked(st, &path, &preview.fingerprint, overwrite, &quiet))
        .await
        .unwrap();
    assert_eq!(got.created_person_ids, std::slice::from_ref(&id));
    assert!(read(&store, move |tx| s::person(tx, &id)).await.card_json.contains("new"));
}

#[tokio::test]
async fn imported_card_with_unusable_rule_keeps_valid_sibling() {
    let scripts = json!([
        {"scriptName":"too long", "findRegex":"hello", "replaceString":"x".repeat(t::MAX_REPLACEMENT_BYTES + 1), "placement":[2]},
        {"scriptName":"valid", "findRegex":"hello", "replaceString":"world", "placement":[2]}
    ]);
    let card = json!({"name":"Example", "description":"Plain text", "extensions":{"regex_scripts":scripts}});
    let decoded = decode(card.to_string().into_bytes(), "Example.json", ("global", None)).unwrap();
    assert_eq!(decoded.person.as_ref().unwrap().name, "Example");
    assert_eq!(decoded.warnings.len(), 1);
    assert!(decoded.warnings[0].contains("replacement exceeds 4096 bytes"));
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let (person, saved) = commit(&store, decoded, vec![]).await.unwrap();
    assert_eq!(person.unwrap().name, "Example");
    let item = &saved[0];
    let active = t::parse_regex_scripts(item.data_json.as_bytes()).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].script_name, "valid");
    assert_eq!(serde_json::from_str::<Value>(&item.raw_json).unwrap(), scripts);
    let replaced = t::RegexProcessor(&active).apply("hello", t::RegexPlacement::AiOutput, t::RegexTarget::Stored, &t::RegexContext::default(), false);
    assert_eq!(replaced.text, "world");
}

#[tokio::test]
async fn archive_import_reports_preserved_inactive_card_and_preset_regex_rules() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let scripts = json!([{"findRegex":"hello","replaceString":"x".repeat(t::MAX_REPLACEMENT_BYTES + 1),"placement":[2]}, {"findRegex":"hello","replaceString":"world","placement":[2]}]);
    let card = json!({"name":"Example","description":"Plain text","extensions":{"regex_scripts":scripts}}).to_string();
    let preset = json!({"prompts":[],"extensions":{"regexScripts":scripts}}).to_string();
    let zip = dir.path().join("import.zip");
    zip_at(
        &zip,
        &[
            ("characters/Example.json", card.as_bytes()),
            ("OpenAI Settings/Example.json", preset.as_bytes()),
        ],
    );
    let got = blocking(&store, move |st| {
        let preview = preview_archive(st, &zip)?;
        assert!(preview.collisions.is_empty());
        import_archive_checked(st, &zip, &preview.fingerprint, vec![], &quiet)
    })
    .await
    .unwrap();
    assert_eq!((got.counts.characters, got.counts.presets, got.counts.regex_sets), (1, 1, 1));
    assert_eq!(got.counts.warnings.len(), 2);
    let items = read(&store, |tx| s::library_list(tx, None, false)).await;
    let preset_item = items.iter().find(|item| item.kind == "preset").unwrap();
    let active = t::parse_preset(preset_item.data_json.as_bytes()).unwrap();
    assert_eq!(active.regex_enabled, Some(true));
    assert_eq!(active.regex_scripts.len(), 1);
    let original: Value = serde_json::from_str(&preset_item.raw_json).unwrap();
    assert_eq!(original["extensions"]["regexScripts"], scripts);
    let exported = t::export_preset_value(&active, &preset_item.raw_json);
    assert_eq!(exported["extensions"]["regex_scripts"].as_array().unwrap().len(), 1);
    assert!(exported["extensions"].get("regexScripts").is_none());
}

#[tokio::test]
async fn checked_archive_imports_chat_even_when_card_and_avatar_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let chat = concat!(
        "{\"user_name\":\"Reader\",\"character_name\":\"Missing Card\"}\n",
        "{\"name\":\"Reader\",\"is_user\":true,\"send_date\":\"2024-05-01T12:00:00Z\",\"mes\":\"Hello\"}\n",
        "{\"name\":\"Missing Card\",\"is_user\":false,\"send_date\":\"2024-05-01T12:01:00Z\",\"mes\":\"World\"}\n"
    );
    let zip = dir.path().join("missing.zip");
    zip_at(&zip, &[("chats/Missing Card/Talk.jsonl", chat.as_bytes())]);
    let got = blocking(&store, move |st| {
        let preview = preview_archive(st, &zip)?;
        assert!(preview.collisions.is_empty());
        import_archive_checked(st, &zip, &preview.fingerprint, vec![], &quiet)
    })
    .await
    .unwrap();
    assert_eq!(got.counts.chats, 1);
    assert_eq!(got.counts.characters, 1);
    assert_eq!(got.counts.personas, 1);
    assert!(!got.counts.warnings.is_empty());
    let story = got.created_story_ids[0].clone();
    let events = read(&store, move |tx| s::timeline(tx, &story, None, &[], 10)).await.events;
    assert_eq!(events.iter().map(|event| event.body.as_str()).collect::<Vec<_>>(), ["Hello", "World"]);
    assert_eq!(events[0].real_at_ms, 1714564800000);
    assert_eq!(events[1].real_at_ms, 1714564860000);
}

#[test]
fn standalone_regex_import_retains_unusable_rules_and_valid_sibling() {
    let source = json!([
        {"findRegex":"hello","replaceString":"x".repeat(t::MAX_REPLACEMENT_BYTES + 1),"placement":[2]},
        {"findRegex":"hello","replaceString":"world","placement":[2],"substituteRegex":true,"minDepth":-1}
    ]);
    assert!(t::parse_regex_scripts(source.to_string().as_bytes()).is_err());
    let decoded = decode(source.to_string().into_bytes(), "rules.json", ("global", None)).unwrap();
    assert_eq!(decoded.warnings.len(), 1);
    let item = &decoded.items[0];
    assert_eq!(serde_json::from_str::<Value>(item.raw_json.as_ref().unwrap()).unwrap(), source);
    let active = t::parse_regex_scripts(item.data_json.as_bytes()).unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].replace_string, "world");
}

#[tokio::test]
async fn new_chat_retains_unavailable_assets_without_reusing_unselected_people() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let missing = stage_image(dir.path(), &png(1)).unwrap();
    let sha = missing.sha256.clone();
    let (existing, _) = commit(
        &store,
        decode(
            json!({"name":"Borrowed name","description":"Existing"}).to_string().into_bytes(),
            "existing.json",
            ("global", None),
        )
        .unwrap(),
        vec![],
    )
    .await
    .unwrap();
    let existing = existing.unwrap();
    // Registered synthetic image, but its file is absent. No real assets are touched.
    store.db.execute_write(move |tx| missing.register(tx)).await.unwrap();
    blobs::discard(dir.path(), &sha).unwrap();
    let stage = json!({"version":1,"textHash":crate::script_runtime::body_sha256("Hello"),"swipe":0,"cues":[
        {"textOffset":0,"background":{"blobSha256":sha,"label":"Landscape"},"characters":[{"personId":existing.id,"name":"Borrowed name","expression":"neutral","position":"center"}]}
    ]});
    let header = json!({"user_name":"Reader","character_name":"Borrowed name","chat_metadata":{
        "sandcastle":{"game":{"version":1,"variables":[
            {"key":"unowned","type":"text","initial":"must not import","visibility":"private","ownerPersonId":existing.id},
            {"key":"safe","type":"text","initial":"start","visibility":"public"}
        ]}},"variables":{"unowned":"private current value","safe":"public current value"}
    }});
    let event = json!({"name":"Borrowed name","is_user":false,"send_date":"2024-05-01T12:00:00Z","mes":"Hello","extra":{"sandcastle":{"stage":stage}}});
    let log = t::parse_chat_jsonl(format!("{header}\n{event}\n").as_bytes()).unwrap();
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    let made = store
        .db
        .execute_write(move |tx| {
            import_new_chat(
                tx,
                hook.as_ref(),
                log,
                NewChatTarget {
                    title: None,
                    persona_id: None,
                    character_id: None,
                    channel: "scene".into(),
                    source_owner: None,
                },
                &data_dir,
            )
        })
        .await
        .unwrap();
    assert_eq!(made.created_people.len(), 2);
    assert!(made.created_people.iter().all(|(_, id)| id != &existing.id));
    assert!(made.warnings.iter().any(|warning| warning.contains("3 unavailable")));
    assert!(made.warnings.iter().any(|warning| warning.contains("private game variables")));
    let story = made.story_id.clone();
    read(&store, {
        let story = story.clone();
        move |tx| {
            let record = s::story(tx, &story)?;
            assert!(!record.meta_json.contains("private current value"));
            assert!(!record.meta_json.contains("must not import"));
            assert!(crate::game::StoryGameMeta::of(&record.meta_json).is_some());
            let now = crate::variables::compute(tx, &story, &[], None, None)?;
            assert_eq!(now.state.get("unowned"), None);
            assert_eq!(now.state.get("safe").map(|v| t::text(&v)), Some("public current value".into()));
            Ok(())
        }
    })
    .await;
    let current = read(&store, move |tx| s::timeline(tx, &story, None, &[], 10)).await.events;
    assert_eq!(current[0].body, "Hello");
    assert_eq!(current[0].real_at_ms, 1714564800000);
    assert_ne!(current[0].actor_id.as_deref(), Some(existing.id.as_str()));
    let meta: Value = serde_json::from_str(&current[0].meta_json).unwrap();
    assert!(meta["stage"]["cues"][0].get("background").is_none());
    assert_eq!(meta["stage"]["cues"][0]["characters"], json!([]));
    let unresolved = meta["tavernUnavailableRefs"]["0"].as_array().unwrap();
    assert_eq!(unresolved.len(), 2);
    let parts: Vec<String> = serde_json::from_value(unresolved[0]["referenceParts"].clone()).unwrap();
    assert_eq!(parts.join(""), sha);
    assert!(!current[0].meta_json.contains(&sha), "inert reference must not be indexed as an active blob");
    let old = existing.id.clone();
    assert_eq!(read(&store, move |tx| s::person(tx, &old)).await, existing);
    let before = read(&store, |tx| Ok((s::list_people(tx, false)?.len(), s::list_stories(tx, false)?.len()))).await;
    let log = t::parse_chat_jsonl(format!("{header}\n{event}\n").as_bytes()).unwrap();
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    assert!(store
        .db
        .execute_write(move |tx| import_new_chat(
            tx,
            hook.as_ref(),
            log,
            NewChatTarget {
                title: None,
                persona_id: None,
                character_id: Some("not-a-person".into()),
                channel: "scene".into(),
                source_owner: None
            },
            &data_dir
        ))
        .await
        .is_err());
    assert_eq!(
        read(&store, |tx| Ok((s::list_people(tx, false)?.len(), s::list_stories(tx, false)?.len()))).await,
        before,
        "explicit invalid target rolls back even newly created placeholders"
    );
}

#[tokio::test]
async fn archive_settings_regex_import_keeps_valid_sibling_and_original_data() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let scripts = json!([{"findRegex":"hello","replaceString":"x".repeat(t::MAX_REPLACEMENT_BYTES + 1),"placement":[2]}, {"findRegex":"hello","replaceString":"world","placement":[2]}]);
    let settings = json!({"extension_settings":{"regex":scripts}}).to_string();
    let zip = dir.path().join("settings.zip");
    zip_at(&zip, &[("settings.json", settings.as_bytes())]);
    let got = blocking(&store, move |st| {
        let preview = preview_archive(st, &zip)?;
        import_archive_checked(st, &zip, &preview.fingerprint, vec![], &quiet)
    })
    .await
    .unwrap();
    assert_eq!(got.counts.regex_sets, 1);
    assert!(got.counts.warnings.iter().any(|w| w.contains("replacement exceeds")));
    let items = read(&store, |tx| s::library_list(tx, Some("regex"), false)).await;
    assert_eq!(serde_json::from_str::<Value>(&items[0].raw_json).unwrap(), scripts);
    assert_eq!(t::parse_regex_scripts(items[0].data_json.as_bytes()).unwrap().len(), 1);
}

#[tokio::test]
async fn checked_archive_replacement_keeps_prior_story_live_and_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let card = json!({"name":"Aria","description":"Plain card"}).to_string();
    let zip = dir.path().join("replace.zip");
    let log = |body: &str| {
        format!(
            "{}\n{}",
            json!({"user_name":"Reader","character_name":"Aria"}),
            json!({"name":"Reader","is_user":true,"mes":body,"send_date":"2024-05-01T12:00:00Z"})
        )
    };
    let old = log("Old text");
    zip_at(&zip, &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Talk.jsonl", old.as_bytes())]);
    let first = blocking(&store, {
        let zip = zip.clone();
        move |st| import_archive(st, &zip, &quiet)
    })
    .await
    .unwrap();
    let previous = first.created_story_ids[0].clone();
    let fresh = log("New text");
    zip_at(&zip, &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Talk.jsonl", fresh.as_bytes())]);
    let got = blocking(&store, move |st| {
        let preview = preview_archive(st, &zip)?;
        let choices = preview
            .collisions
            .iter()
            .map(|row| TavernArchiveDecisionV1 {
                key: row.key.clone(),
                action: if row.kind == "persona_fallback" {
                    TavernArchiveActionV1::Reuse
                } else {
                    TavernArchiveActionV1::Overwrite
                },
                target: row.matches.first().cloned(),
            })
            .collect();
        import_archive_checked(st, &zip, &preview.fingerprint, choices, &quiet)
    })
    .await
    .unwrap();
    assert_eq!(got.counts.chats, 1);
    let new = got.created_story_ids[0].clone();
    assert_ne!(previous, new);
    read(&store, move |tx| {
        let prior = s::story(tx, &previous)?;
        assert!(prior.title.starts_with("Talk"));
        assert_ne!(prior.title, "Talk");
        assert_eq!(prior.deleted_at_ms, None);
        assert_eq!(s::story(tx, &new)?.title, "Talk");
        assert_eq!(s::timeline(tx, &previous, None, &[], 10)?.events[0].body, "Old text");
        let imported = s::timeline(tx, &new, None, &[], 10)?;
        assert_eq!(imported.events[0].body, "New text");
        assert_eq!(imported.events[0].real_at_ms, 1714564800000);
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn standalone_replacement_checks_exact_source_and_stale_target_and_keeps_old_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let raw = |body: &str| {
        format!(
            "{}\n{}",
            json!({"user_name":"Reader","character_name":"Aria"}),
            json!({"name":"Reader","is_user":true,"mes":body,"send_date":"2024-05-01T12:00:00Z"})
        )
    };
    let (hash, log) = checked_chat_source(raw("Old").as_bytes(), None).unwrap();
    assert!(checked_chat_source(raw("Different").as_bytes(), Some(&hash)).is_err());
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    let prior = store
        .db
        .execute_write(move |tx| {
            import_new_chat(
                tx,
                hook.as_ref(),
                log,
                NewChatTarget {
                    title: Some("Talk".into()),
                    persona_id: None,
                    character_id: None,
                    channel: "scene".into(),
                    source_owner: None,
                },
                &data_dir,
            )
        })
        .await
        .unwrap()
        .story_id;
    let (persona, character) = read(&store, {
        let prior = prior.clone();
        move |tx| {
            Ok((
                s::story(tx, &prior)?.persona_id.unwrap(),
                s::non_persona_cast(tx, &prior)?.into_iter().next().unwrap(),
            ))
        }
    })
    .await;
    store
        .db
        .execute_write({
            let prior = prior.clone();
            move |tx| {
                tx.execute(
                    "INSERT INTO proactive_policies(story_id,enabled,updated_at) VALUES(?,1,?)",
                    (&prior, s::now_ms()),
                )?;
                Ok(())
            }
        })
        .await
        .unwrap();
    assert!(read(&store, |tx| preview_chat_replacement(tx, "Talk")).await[0].chat_replace_token.is_none());
    store
        .db
        .execute_write({
            let prior = prior.clone();
            move |tx| {
                tx.execute("UPDATE proactive_policies SET enabled=0 WHERE story_id=?", [prior])?;
                Ok(())
            }
        })
        .await
        .unwrap();
    let stale = read(&store, |tx| preview_chat_replacement(tx, "Talk")).await.remove(0);
    let hook = store.hook.clone();
    store
        .db
        .execute_write({
            let prior = prior.clone();
            move |tx| {
                s::mutate_event(tx, hook.as_ref(), &prior, 1, s::EventMutation::EditBody("Edited old".into()))?;
                Ok(())
            }
        })
        .await
        .unwrap();
    let target = || NewChatTarget {
        title: Some("Talk".into()),
        persona_id: Some(persona.clone()),
        character_id: Some(character.clone()),
        channel: "scene".into(),
        source_owner: None,
    };
    let attempt = |selected: TavernImportConflictV1| {
        let target = target();
        let hook = store.hook.clone();
        let data_dir = store.data_dir.clone();
        let log = checked_chat_source(raw("New").as_bytes(), None).unwrap().1;
        store
            .db
            .execute_write(move |tx| replace_chat(tx, hook.as_ref(), log, target, &data_dir, selected))
    };
    assert!(attempt(stale).await.is_err());
    assert_eq!(read(&store, |tx| s::list_stories(tx, false)).await.len(), 1);
    let selected = read(&store, |tx| preview_chat_replacement(tx, "Talk")).await.remove(0);
    let new = attempt(selected).await.unwrap().story_id;
    read(&store, move |tx| {
        let old = s::story(tx, &prior)?;
        let current = s::story(tx, &new)?;
        assert_eq!(old.deleted_at_ms, None);
        assert_ne!(old.title, "Talk");
        assert_eq!(current.title, "Talk");
        assert_eq!(s::timeline(tx, &prior, None, &[], 10)?.events[0].body, "Edited old");
        assert_eq!(s::timeline(tx, &new, None, &[], 10)?.events[0].body, "New");
        assert_eq!(
            serde_json::from_str::<Value>(&current.meta_json).unwrap()["tavernPreviousVersionStoryId"],
            prior
        );
        assert!(serde_json::from_str::<Value>(&old.meta_json)
            .unwrap()
            .get("tavernPreviousVersionStoryId")
            .is_none());
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn repeated_jsonl_and_archive_replacements_preserve_branches_phone_memories_and_relations() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let raw = |body: &str, send_date: &str| {
        format!(
            "{}\n{}",
            json!({"user_name":"Reader","character_name":"Aria"}),
            json!({"name":"Reader","is_user":true,"mes":body,"send_date":send_date})
        )
    };
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    let v1_log = checked_chat_source(raw("Turn v1", "2024-05-01T12:00:00Z").as_bytes(), None).unwrap().1;
    let v1 = store
        .db
        .execute_write(move |tx| {
            import_new_chat(
                tx,
                hook.as_ref(),
                v1_log,
                NewChatTarget {
                    title: Some("Talk".into()),
                    persona_id: None,
                    character_id: None,
                    channel: "scene".into(),
                    source_owner: None,
                },
                &data_dir,
            )
        })
        .await
        .unwrap()
        .story_id;
    let (persona, character) = read(&store, {
        let v1 = v1.clone();
        move |tx| {
            Ok((
                s::story(tx, &v1)?.persona_id.unwrap(),
                s::non_persona_cast(tx, &v1)?.into_iter().next().unwrap(),
            ))
        }
    })
    .await;
    let dm_channel = s::canonical_pair_channel("dm", &persona, &character).unwrap();
    let fork_id = store
        .db
        .execute_write({
            let v1 = v1.clone();
            let persona = persona.clone();
            let character = character.clone();
            let dm_channel = dm_channel.clone();
            move |tx| {
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: v1.clone(),
                        uid: None,
                        channel: "scene".into(),
                        kind: "chapter".into(),
                        actor_id: None,
                        place: None,
                        body: "Chapter 1".into(),
                        audience_ids: vec![persona.clone(), character.clone()],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: v1.clone(),
                        uid: None,
                        channel: dm_channel,
                        kind: "talk".into(),
                        actor_id: Some(character.clone()),
                        place: None,
                        body: "Phone note on v1".into(),
                        audience_ids: vec![persona.clone(), character.clone()],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
                memory_core::upsert_world_fact(
                    tx,
                    memory_core::UpsertWorldFactInput {
                        story_id: v1.clone(),
                        kind: "place".into(),
                        fact_key: "harbor".into(),
                        title: "Harbor".into(),
                        detail: "Met at pier 7".into(),
                        status: None,
                        origin_seq: Some(1),
                        story_date: None,
                        volatile: None,
                        witness_ids: Some(vec![persona.clone(), character.clone()]),
                    },
                )?;
                memory_core::upsert_character_memory(
                    tx,
                    memory_core::CharacterMemoryInput {
                        story_id: v1.clone(),
                        owner_id: character.clone(),
                        topic_key: "trust".into(),
                        summary: "Reader kept the promise".into(),
                        emotion: "trust".into(),
                        tension: "calm".into(),
                        story_date: String::new(),
                        origin_seq: Some(1),
                        is_private: false,
                    },
                )?;
                Ok(s::fork_story(tx, &v1, None, "Side branch")?.id)
            }
        })
        .await
        .unwrap();

    let replace_with = |body: &str, send_date: &str, selected: TavernImportConflictV1| {
        let target = NewChatTarget {
            title: Some("Talk".into()),
            persona_id: Some(persona.clone()),
            character_id: Some(character.clone()),
            channel: "scene".into(),
            source_owner: None,
        };
        let hook = store.hook.clone();
        let data_dir = store.data_dir.clone();
        let log = checked_chat_source(raw(body, send_date).as_bytes(), None).unwrap().1;
        store
            .db
            .execute_write(move |tx| replace_chat(tx, hook.as_ref(), log, target, &data_dir, selected))
    };

    let first_matches = read(&store, |tx| preview_chat_replacement(tx, "Talk")).await;
    assert_eq!(first_matches.len(), 1);
    assert_eq!(first_matches[0].id, v1);
    let v2 = replace_with("Turn v2", "2024-05-02T12:00:00Z", first_matches[0].clone())
        .await
        .unwrap()
        .story_id;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let second_matches = read(&store, |tx| preview_chat_replacement(tx, "Talk")).await;
    assert_eq!(second_matches.len(), 1);
    assert_eq!(second_matches[0].id, v2);
    let v3 = replace_with("Turn v3", "2024-05-03T12:00:00Z", second_matches[0].clone())
        .await
        .unwrap()
        .story_id;

    assert_ne!(v1, v2);
    assert_ne!(v2, v3);
    assert_ne!(v1, v3);
    read(&store, {
        let v1 = v1.clone();
        let v2 = v2.clone();
        let v3 = v3.clone();
        let fork_id = fork_id.clone();
        let viewers = vec![persona.clone(), character.clone()];
        let dm_channel = dm_channel.clone();
        move |tx| {
            let s1 = s::story(tx, &v1)?;
            let s2 = s::story(tx, &v2)?;
            let s3 = s::story(tx, &v3)?;
            let fork = s::story(tx, &fork_id)?;
            assert_eq!(s1.deleted_at_ms, None);
            assert_eq!(s2.deleted_at_ms, None);
            assert_eq!(s3.deleted_at_ms, None);
            assert!(s1.title.starts_with("Talk (Previous version "));
            assert!(s2.title.starts_with("Talk (Previous version "));
            assert_ne!(s1.title, s2.title);
            assert_eq!(s3.title, "Talk");
            assert_eq!(fork.parent_id.as_deref(), Some(v1.as_str()));
            let v1_scene = s::timeline(tx, &v1, Some("scene"), &[], 10)?.events;
            assert!(v1_scene.iter().any(|e| e.kind == "chapter" && e.body == "Chapter 1"));
            let v1_phone = s::timeline(tx, &v1, Some(&dm_channel), &[], 10)?.events;
            assert_eq!(v1_phone.len(), 1);
            assert_eq!(v1_phone[0].body, "Phone note on v1");
            let v1_mem = memory_core::list_memories(tx, &v1, &viewers, true, false)?;
            assert_eq!(v1_mem.world_facts.len(), 1);
            assert_eq!(v1_mem.character_memories.len(), 1);
            let v2_scene = s::timeline(tx, &v2, Some("scene"), &[], 10)?.events;
            assert_eq!(v2_scene[0].body, "Turn v2");
            assert_eq!(v2_scene[0].real_at_ms, 1714651200000);
            let v3_scene = s::timeline(tx, &v3, Some("scene"), &[], 10)?.events;
            assert_eq!(v3_scene[0].body, "Turn v3");
            assert_eq!(v3_scene[0].real_at_ms, 1714737600000);
            Ok(())
        }
    })
    .await;

    // Repeated ZIP archive replacement with fingerprint rollback and prior phone/branch preservation.
    let card = json!({"name":"Aria","description":"Plain card"}).to_string();
    let zip = dir.path().join("repeated.zip");
    let trip1 = raw("Trip v1", "2024-06-01T09:00:00Z");
    zip_at(&zip, &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Trip.jsonl", trip1.as_bytes())]);
    let a1 = blocking(&store, {
        let zip = zip.clone();
        move |st| {
            let preview = preview_archive(st, &zip)?;
            let choices = preview
                .collisions
                .iter()
                .map(|row| TavernArchiveDecisionV1 {
                    key: row.key.clone(),
                    action: if row.kind == "persona_fallback" {
                        TavernArchiveActionV1::Reuse
                    } else {
                        TavernArchiveActionV1::Overwrite
                    },
                    target: row.matches.first().cloned(),
                })
                .collect();
            import_archive_checked(st, &zip, &preview.fingerprint, choices, &quiet)
        }
    })
    .await
    .unwrap()
    .created_story_ids[0]
        .clone();
    let a1_fork = store
        .db
        .execute_write({
            let a1 = a1.clone();
            let persona = persona.clone();
            let character = character.clone();
            let dm_channel = dm_channel.clone();
            move |tx| {
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: a1.clone(),
                        uid: None,
                        channel: dm_channel,
                        kind: "talk".into(),
                        actor_id: Some(character.clone()),
                        place: None,
                        body: "Archive phone note".into(),
                        audience_ids: vec![persona, character],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
                Ok(s::fork_story(tx, &a1, None, "Archive branch")?.id)
            }
        })
        .await
        .unwrap();

    let trip2 = raw("Trip v2", "2024-06-02T09:00:00Z");
    zip_at(&zip, &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Trip.jsonl", trip2.as_bytes())]);
    let stale_preview = blocking(&store, {
        let zip = zip.clone();
        move |st| preview_archive(st, &zip)
    })
    .await
    .unwrap();
    let trip2_tampered = raw("Trip v2 tampered", "2024-06-02T09:00:00Z");
    zip_at(
        &zip,
        &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Trip.jsonl", trip2_tampered.as_bytes())],
    );
    let count_before = read(&store, |tx| s::list_stories(tx, false)).await.len();
    assert!(blocking(&store, {
        let zip = zip.clone();
        let fp = stale_preview.fingerprint.clone();
        move |st| import_archive_checked(st, &zip, &fp, vec![], &quiet)
    })
    .await
    .is_err());
    assert_eq!(read(&store, |tx| s::list_stories(tx, false)).await.len(), count_before);

    let replace_archive = |body: &str, send_date: &str| {
        let zip = zip.clone();
        let card = card.clone();
        let content = raw(body, send_date);
        let store = store.clone();
        async move {
            zip_at(
                &zip,
                &[("characters/Aria.json", card.as_bytes()), ("chats/Aria/Trip.jsonl", content.as_bytes())],
            );
            blocking(&store, move |st| {
                let preview = preview_archive(st, &zip)?;
                let choices = preview
                    .collisions
                    .iter()
                    .map(|row| TavernArchiveDecisionV1 {
                        key: row.key.clone(),
                        action: if row.kind == "persona_fallback" {
                            TavernArchiveActionV1::Reuse
                        } else {
                            TavernArchiveActionV1::Overwrite
                        },
                        target: row.matches.first().cloned(),
                    })
                    .collect();
                import_archive_checked(st, &zip, &preview.fingerprint, choices, &quiet)
            })
            .await
            .unwrap()
            .created_story_ids[0]
                .clone()
        }
    };

    let a2 = replace_archive("Trip v2", "2024-06-02T09:00:00Z").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let a3 = replace_archive("Trip v3", "2024-06-03T09:00:00Z").await;
    assert_ne!(a1, a2);
    assert_ne!(a2, a3);
    read(&store, move |tx| {
        let r1 = s::story(tx, &a1)?;
        let r2 = s::story(tx, &a2)?;
        let r3 = s::story(tx, &a3)?;
        assert_eq!(r1.deleted_at_ms, None);
        assert_eq!(r2.deleted_at_ms, None);
        assert_eq!(r3.deleted_at_ms, None);
        assert!(r1.title.starts_with("Trip (Previous version "));
        assert!(r2.title.starts_with("Trip (Previous version "));
        assert_ne!(r1.title, r2.title);
        assert_eq!(r3.title, "Trip");
        assert_eq!(s::story(tx, &a1_fork)?.parent_id.as_deref(), Some(a1.as_str()));
        assert_eq!(s::timeline(tx, &a1, Some(&dm_channel), &[], 10)?.events[0].body, "Archive phone note");
        let latest = s::timeline(tx, &a3, Some("scene"), &[], 10)?.events;
        assert_eq!(latest[0].body, "Trip v3");
        assert_eq!(latest[0].real_at_ms, 1717405200000);
        Ok(())
    })
    .await;
}
