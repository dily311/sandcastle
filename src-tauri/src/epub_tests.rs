use super::*;

use crate::{
    app_settings::{AppSettingsPatchV1, ReasoningFormatV1, ReasoningSettingsV1},
    outline,
};
use s::{rusqlite::params, StoryTransaction as Tx};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Cursor, Read},
    sync::atomic::AtomicBool,
};
use sync_core::blobs::Blob;

struct Shelf {
    store: StoryStore,
    home: tempfile::TempDir,
}
impl Shelf {
    async fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let store = StoryStore::open_file(home.path()).unwrap();
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES
                ('a','persona','A',0,0),('b','persona','B',0,0),('y','character','유나',0,0),('m','character','민지',0,0);
                INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES
                ('s','The lighthouse','a',0,0,0),('other','Another','b',0,0,0);
                INSERT INTO story_cast VALUES ('s','a',0),('s','y',0),('s','m',0);",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        Self { store, home }
    }
    fn input(&self) -> EpubPreviewInputV1 {
        EpubPreviewInputV1 {
            story_id: "s".into(),
            viewer_id: Some("a".into()),
            ..Default::default()
        }
    }
    async fn event(&self, seq: i64, kind: &'static str, body: &str, meta: Value) {
        let text = body.to_owned();
        self.store.db.execute_write(move |tx| insert(tx, seq, kind, &text, &meta)).await.unwrap();
    }
    async fn preview(&self, input: EpubPreviewInputV1) -> EpubPreviewV1 {
        preview(&self.store, &self.store.epub, input).await.unwrap()
    }
    fn page(&self, p: &EpubPreviewV1) -> EpubEntriesPageV1 {
        self.store.epub.with(&p.preview_id, |s| entries_page(s, None, 200).unwrap()).unwrap()
    }
    async fn save(&self, p: &EpubPreviewV1, illustrated: bool, dest: &Path) {
        let cache = tempfile::tempdir().unwrap();
        let result = export_to_path(
            &self.store,
            &self.store.epub,
            export_input(p, illustrated),
            cache.path(),
            |_| async { Ok(Some(dest.to_owned())) },
            &|_| {},
        )
        .await
        .unwrap();
        assert!(
            matches!(result.outcome, EpubExportOutcomeV1::Saved { .. } | EpubExportOutcomeV1::SavedSyncWarning { .. }),
            "{result:?}"
        );
        verify_epub_structure(fs::File::open(dest).unwrap()).unwrap();
    }
    async fn picture(&self, rotate: bool) -> String {
        let mut bytes = Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(32, 18).write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        let mut bytes = bytes.into_inner();
        if rotate {
            let exif = b"Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
            bytes.splice(2..2, [&[255, 225, 0, (exif.len() + 2) as u8][..], exif].concat());
        }
        let blob = Blob::stage(self.home.path(), "image/jpeg", &bytes).unwrap();
        let sha = blob.sha256.clone();
        self.store
            .db
            .execute_write(move |tx| {
                blob.register(tx)?;
                s::grant_blob(tx, &blob.sha256, "global", None, None, &[])
            })
            .await
            .unwrap();
        sha
    }
    fn settings(&self, reasoning: ReasoningSettingsV1) {
        self.store
            .settings
            .update(AppSettingsPatchV1 {
                reasoning: Some(reasoning),
                ..Default::default()
            })
            .unwrap();
    }
}
fn insert(tx: &Tx<'_>, seq: i64, kind: &str, body: &str, meta: &Value) -> s::Result<()> {
    let channel = if kind == "illustration" { "notice:illustrations" } else { "scene" };
    tx.execute(
        "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,meta_json)
        VALUES('s',?1,?2,1,1,?3,?4,?5,?6)",
        params![seq, format!("evt-{seq}"), channel, kind, body, meta.to_string()],
    )?;
    Ok(())
}
fn export_input(p: &EpubPreviewV1, illustrated: bool) -> EpubExportInputV1 {
    EpubExportInputV1 {
        preview_id: p.preview_id.clone(),
        story_id: p.story_id.clone(),
        viewer_id: p.viewer_id.clone(),
        selected_chapter_seqs: p.chapters.iter().filter(|c| c.selected).map(|c| c.seq.clone()).collect(),
        include_illustrations: illustrated,
        cover_sha256: p.cover_sha256.clone(),
        title: p.sanitized_title.clone(),
        author: p.sanitized_author.clone(),
        acknowledged_broken_sha256s: p.broken_images.iter().map(|i| i.sha256.clone()).collect(),
        acknowledged_converted_sha256s: p.converted_images.iter().map(|i| i.sha256.clone()).collect(),
        expected_visibility_epoch: p.visibility_epoch.clone(),
        expected_restore_generation: p.restore_generation.clone(),
    }
}
fn contents(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut result = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut text = String::new();
        if !f.name().starts_with("OEBPS/images/") {
            f.read_to_string(&mut text).unwrap();
        }
        assert!(result.insert(f.name().to_owned(), text).is_none());
    }
    result
}
fn formats(count: usize) -> ReasoningSettingsV1 {
    ReasoningSettingsV1 {
        formats: (0..count)
            .map(|i| {
                (
                    i.to_string(),
                    ReasoningFormatV1 {
                        open: if i < 2 { "[[".into() } else { format!("[[{i}|") },
                        close: if i == 0 { "]]".into() } else { format!("|{i}]]") },
                    },
                )
            })
            .collect(),
    }
}
const CROSS: &str = "<recall><note key='k'></recall>PRIVATE_NOTE</note>public";
#[test]
fn every_hidden_tag_has_its_own_cursor_even_after_remapping() {
    let mut reasoning = formats(1);
    for text in [
        CROSS,
        "<updateVar key='a'><note key='k'></updateVar>PRIVATE_NOTE</note>public",
        "<bgm id='1'><note key='k'></bgm>PRIVATE_NOTE</note>public",
        "<note\x0ckey='k'>PRIVATE_NOTE</note>public",
        "<style><note key='k'></style>PRIVATE_NOTE</note>public",
        "<script><updateVar key='x'></script>PRIVATE_NOTE</updateVar>public",
        "[[<no<think>x</think>te key='k'>]]PRIVATE_NOTE</note>public",
        "{{<no<think>x</think>te key='k'>}}PRIVATE_NOTE</note>public",
        "<think><sms to='x'></think><no</sms>te key='k'>PRIVATE_NOTE</note>public",
        "<think><sms to='x'></think><no<think>x</think>te key='k'></sms>PRIVATE_NOTE</note>public",
        "<up<think>x</think>dateVar>PRIVATE_NOTE</updateVar>public",
        "<let<think>x</think>ter to='A'>PRIVATE_NOTE</letter>public",
        "HIDDEN</think>public",
    ] {
        let SanitizeOutcome::Ok(t) = sanitize::sanitize_epub_text(text, &reasoning) else {
            panic!("{text}")
        };
        assert!(!t.contains("PRIVATE") && !t.contains("HIDDEN") && t.ends_with("public"), "{text} => {t:?}");
    }
    assert_eq!(outline::plain(CROSS, 160), "public");
    for text in ["<recall><note key='k'></recall>PRIVATE_NOTE", "[[<no<think>x</think>te key='k'>]]PRIVATE_NOTE"] {
        assert_eq!(sanitize::sanitize_epub_text(text, &reasoning), SanitizeOutcome::Ok(String::new()));
    }
    reasoning.formats.insert(
        "b".into(),
        ReasoningFormatV1 {
            open: "[[".into(),
            close: "END".into(),
        },
    );
    assert_eq!(
        sanitize::sanitize_epub_text("[[X]]PRIVATE_NOTEENDpublic", &reasoning),
        SanitizeOutcome::Ok("public".into())
    );
    let prose = "x".repeat(32768);
    assert_eq!(sanitize::sanitize_epub_text(&prose, &formats(32)), SanitizeOutcome::Ok(prose));
}
#[tokio::test]
async fn budget_overflow_is_attributed_and_never_silent() {
    let shelf = Shelf::new().await;
    shelf.event(1, "chapter", "Chapter", json!({"chapterAfterSeq":0})).await;
    shelf.event(2, "assistant", "text", json!({})).await;
    shelf.settings(formats(33));
    let p = shelf.preview(shelf.input()).await;
    assert_eq!(p.sanitize_budget_dropped_count, 4);
    for (name, seq) in [("title", None), ("author", None), ("chapterTitle", Some("1")), ("event", Some("2"))] {
        let warning = EpubWarningV1::SanitizeBudgetExceeded {
            target: name.into(),
            event_seq: seq.map(str::to_owned),
        };
        assert!(p.warnings.contains(&warning));
        assert_eq!(
            serde_json::to_value(&warning).unwrap(),
            json!({"code":"sanitizeBudgetExceeded","target":name,"eventSeq":seq})
        );
    }
    let mut nested = "".to_owned();
    for _ in 0..8 {
        nested = format!("<no{nested}te/>");
    }
    for (text, reasoning) in [(nested, formats(0)), ("x".repeat(1024 * 1024), formats(32))] {
        shelf.settings(reasoning);
        shelf
            .store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE event SET body=? WHERE seq=2", [text])?;
                Ok(())
            })
            .await
            .unwrap();
        let p = shelf.preview(shelf.input()).await;
        assert_eq!(p.sanitize_budget_dropped_count, 1);
        assert!(p.warnings.contains(&EpubWarningV1::SanitizeBudgetExceeded {
            target: "event".into(),
            event_seq: Some("2".into())
        }));
    }
}
#[tokio::test]
async fn exported_books_for_epubcheck() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("target/epub-fixtures");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let jar = std::env::var_os("EPUBCHECK_JAR");
    for name in [
        "prose-only",
        "prose-plus-cover",
        "illustrations-dedup-converted",
        "korean-emoji-multispeaker-sanitized",
        "unchaptered",
    ] {
        let shelf = Shelf::new().await;
        let mut input = shelf.input();
        let mut meta = json!({});
        let mut body = "Rain & wind. 1 < 2.".to_owned();
        let mut heading = "The shore";
        match name {
            "prose-plus-cover" | "illustrations-dedup-converted" => {
                let convert = name.starts_with("illustrations");
                let sha = shelf.picture(convert).await;
                meta = json!({"attachments":[sha,sha]});
                input.include_illustrations = convert;
                if !convert {
                    input.cover_sha256 = Some(sha);
                }
            }
            "korean-emoji-multispeaker-sanitized" => {
                heading = CROSS;
                body = format!("파도가 일었다 🌊\n[유나|happy]: 안녕!\n[민지]： 반가워.\n{CROSS}");
                input.title_override = Some(format!("등대 {CROSS}"));
                input.author_override = Some(format!("작가 {CROSS}"));
            }
            _ => {}
        }
        shelf.event(1, "assistant", &body, meta).await;
        if name != "unchaptered" {
            shelf.event(2, "chapter", heading, json!({"chapterAfterSeq":0})).await;
        }
        let illustrated = input.include_illustrations;
        let p = shelf.preview(input).await;
        let page = shelf.page(&p);
        assert_eq!(p.chapters[0].virtual_opening, name == "unchaptered");
        assert_eq!(p.converted_images.len(), usize::from(illustrated));
        assert!(!format!("{p:?}{page:?}").contains("PRIVATE"));
        let dest = root.join(format!("{name}.epub"));
        shelf.save(&p, illustrated, &dest).await;
        let files = contents(&dest);
        assert!(files.values().all(|v| !v.contains("PRIVATE")));
        let chapter = &files["OEBPS/text/chapter-0001.xhtml"];
        let opf = &files["OEBPS/package.opf"];
        assert_eq!(opf.contains("cover-image"), name == "prose-plus-cover");
        if illustrated {
            assert_eq!(files.keys().filter(|n| n.ends_with(".png")).count(), 1);
            assert_eq!(chapter.matches("<img ").count(), 2);
        }
        if name.starts_with("korean") {
            assert_eq!(chapter.matches("class=\"speaker\"").count(), 2);
            assert!(chapter.contains("🌊") && opf.contains("등대 public") && files["OEBPS/nav.xhtml"].contains("public"));
        }
        if let Some(jar) = &jar {
            let arg = dest.to_string_lossy();
            let arg = arg.strip_prefix(r"\\?\").unwrap_or(&arg);
            let status = std::process::Command::new("java").arg("-jar").arg(jar).arg(arg).status().unwrap();
            assert!(status.success(), "EPUBCheck failed for {name}");
        }
    }
}

#[tokio::test]
async fn shared_chapter_boundaries_bookmarks_gallery_and_empty_book() {
    let shelf = Shelf::new().await;
    let hash = shelf.picture(false).await;
    shelf
        .store
        .db
        .execute_write(move |tx| {
            for i in 1..=10 {
                insert(tx, i, "user", &format!("line-{i:02}"), &json!({"attachments":[hash]}))?;
            }
            insert(tx, 11, "chapter", "Second", &json!({"chapterAfterSeq":5}))?;
            insert(tx, 12, "chapter", "Empty", &json!({"chapterAfterSeq":10}))?;
            for (i, text) in ["<note>hidden</note>", "<think>hidden</think>", "[Sent a letter]", "[Sent a message]"]
                .iter()
                .enumerate()
            {
                insert(tx, 13 + i as i64, "assistant", text, &json!({}))?;
            }
            for (chapter, seqs) in [(0, 1..=5), (11, 6..=10)] {
                let ask = outline::Ask {
                    chapter: Some(chapter),
                    limit: 50,
                    only: Some((1..=10).collect()),
                    ..Default::default()
                };
                let marked = outline::outline(tx, "s", &ask)?;
                assert!(marked.entries.iter().map(|e| e.seq).eq(seqs.clone()));
                let shots = outline::pictures(tx, "s", None, 50, Some(chapter))?.shots;
                assert!(shots.iter().all(|s| s.source_chapter == Some(chapter)));
                assert!(shots.iter().map(|s| s.source_seq.unwrap()).eq(seqs.rev()));
            }
            Ok(())
        })
        .await
        .unwrap();
    let p = shelf.preview(shelf.input()).await;
    assert_eq!((p.selected_chapter_count, p.output_chapter_count, p.total_entries), (3, 2, 10));
    assert!(shelf
        .page(&p)
        .items
        .iter()
        .enumerate()
        .all(|(i, e)| e.chapter_seq == if i < 5 { "0" } else { "11" }));
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("boundaries.epub");
    shelf.save(&p, false, &file).await;
    let texts = contents(&file);
    assert!(!texts["OEBPS/nav.xhtml"].contains("Empty"));
    assert_eq!(texts["OEBPS/package.opf"].matches("<itemref ").count(), 2);
    for i in 1..=10 {
        for n in [1, 2] {
            assert_eq!(
                texts[&format!("OEBPS/text/chapter-{n:04}.xhtml")].contains(&format!("line-{i:02}")),
                (i <= 5) == (n == 1)
            );
        }
    }
    for selection in [vec![], vec!["12".to_owned()]] {
        let p = shelf
            .preview(EpubPreviewInputV1 {
                selected_chapter_seqs: Some(selection),
                ..shelf.input()
            })
            .await;
        assert!(!p.can_export);
        assert_eq!(p.block_reason.as_deref(), Some("EMPTY_BOOK"));
        let err = export_to_path(
            &shelf.store,
            &shelf.store.epub,
            export_input(&p, false),
            out.path(),
            |_| async { panic!("picker opened") },
            &|_| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err.code(), "EPUB_EMPTY_BOOK");
    }
}
#[tokio::test]
async fn pinned_metadata_full_json_and_inactive_images() {
    let shelf = Shelf::new().await;
    let sha = shelf.picture(false).await;
    shelf
        .event(1, "assistant", &"[A]: x\n".repeat(1500), json!({"attachments":vec![&sha;1100]}))
        .await;
    shelf.event(2, "user", "next", json!({})).await;
    let reads = || DISK_READS.lock().unwrap().iter().filter(|d| *d == shelf.home.path()).count();
    let p = shelf.preview(shelf.input()).await;
    assert_eq!(p.cover_status, EpubCoverStatusV1::Unchecked);
    assert_eq!(
        covers_page(&page_session(&shelf.store, &p.preview_id).await.unwrap(), None, 1).unwrap().items[0].status,
        EpubCoverStatusV1::Unchecked
    );
    assert_eq!(reads(), 0);
    for title in [true, false] {
        let mut input = export_input(&p, false);
        if title {
            input.title.push('!')
        } else {
            input.author.push('!')
        }
        assert_eq!(
            pinned(&shelf.store.epub, &input, &Default::default()).err().unwrap().code(),
            "EPUB_PREVIEW_MISMATCH"
        );
    }
    let p = shelf
        .preview(EpubPreviewInputV1 {
            include_illustrations: true,
            ..shelf.input()
        })
        .await;
    assert_eq!(reads(), 1);
    let page = shelf.page(&p);
    assert!(json_len(&page) <= MAX_PAGE_JSON_BYTES);
    let entry = &page.items[0];
    assert!(entry.truncated && entry.omitted_block_count > 0);
    assert_eq!(entry.blocks.len() + entry.omitted_block_count as usize, 1500);
    assert_eq!(entry.omitted_placement_count, 1068);
    assert_eq!(entry.image_refs, vec![0; 32]);
    assert_eq!(p.image_table[0].sha256, sha);
    assert_eq!(page.next_cursor.as_deref(), Some("1"));
    let json = serde_json::to_value(&page).unwrap();
    assert_eq!(json["items"][0]["omittedPlacementCount"], 1068);
    assert_eq!(json["items"][0]["blocks"][0], json!({"kind":"dialogue","speaker":"A","paragraphs":["x"]}));
    assert_eq!(serde_json::from_value::<EpubEntriesPageV1>(json).unwrap(), page);
    let next = entries_page(&page_session(&shelf.store, &p.preview_id).await.unwrap(), page.next_cursor, 200).unwrap();
    assert_eq!(next.items[0].seq, "2");
    assert_eq!(next.next_cursor, None);
    let json = serde_json::to_value(&p).unwrap();
    assert!(json["estimatedBytes"].is_string() && json["visibilityEpoch"].is_string());
    assert_eq!(json["imageTable"][0]["mimeType"], "image/jpeg");
    assert_eq!(serde_json::from_value::<EpubPreviewV1>(json).unwrap(), p);
    let wire = include_str!("../../src/lib/bindings.ts");
    for key in [
        "sanitizeBudgetDroppedCount",
        "partialDeleted",
        "eventSeq",
        "omittedPlacementCount",
        "pathOrUri",
        "epubProgressV1",
        "sourceChapterSeq",
        "imageRefs",
        "chapterSeq",
    ] {
        assert!(wire.contains(&format!("{key}:")), "{key}");
    }
}
#[tokio::test]
async fn cancel_matrix_and_active_export_is_pinned() {
    use SessionState::*;
    let shelf = Shelf::new().await;
    shelf.event(1, "user", "Hi", json!({})).await;
    let r = &shelf.store.epub;
    for state in [
        PreviewReady,
        Picking,
        Writing,
        Finalizing,
        Publishing,
        Finished,
        Cancelled,
        Failed,
        UncertainBlocked,
    ] {
        let id = shelf.preview(shelf.input()).await.preview_id;
        match state {
            Idle => unreachable!(),
            PreviewReady => {}
            _ => {
                r.begin(&id).unwrap();
                if matches!(state, Writing | Publishing | Finalizing) {
                    assert!(r.advance(&id, Writing));
                }
                if matches!(state, Publishing | Finalizing) {
                    assert!(r.advance(&id, state));
                }
                if matches!(state, Finished | Cancelled | Failed | UncertainBlocked) {
                    r.end(&id, state);
                }
            }
        }
        assert_eq!(r.state(&id), state);
        let c = r.cancel(&id);
        assert_eq!(
            (c.cancelled, c.already_publishing, c.already_finished, c.already_cancelled),
            (
                matches!(state, PreviewReady | Picking | Writing),
                matches!(state, Finalizing | Publishing),
                state == Finished,
                state == Cancelled
            )
        );
        if c.cancelled {
            assert!(r.cancel(&id).already_cancelled);
        }
        r.end(&id, state);
    }
    assert_eq!(r.state("unknown"), Idle);
    assert_eq!(r.cancel("unknown"), Default::default());
    let id = shelf.preview(shelf.input()).await.preview_id;
    r.begin(&id).unwrap();
    for _ in 0..10 {
        let p = shelf.preview(shelf.input()).await;
        assert_eq!(r.begin(&p.preview_id).err(), Some("EPUB_BUSY"));
    }
    assert_eq!(r.state(&id), Picking);
    r.end(&id, Finished);
}

async fn chunk(shelf: &Shelf) -> ChunkCheck {
    let p = shelf.preview(shelf.input()).await;
    shelf
        .store
        .epub
        .with(&p.preview_id, |session| ChunkCheck {
            ask: ask_of(session, shelf.store.settings.get().reasoning),
            fingerprint: session.fingerprint.clone(),
            stamp: session.stamp,
        })
        .unwrap()
}
#[tokio::test]
async fn change_stamp_is_not_content_and_every_sensitive_change_is_detected() {
    let shelf = Shelf::new().await;
    let hash = shelf.picture(false).await;
    shelf.event(1, "user", "Hi", json!({"attachments":[hash]})).await;
    let store = &shelf.store;
    let cancel = AtomicBool::new(false);
    let mut check = chunk(&shelf).await;
    let before = check.stamp;
    let sha = hash.clone();
    store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE story SET title='Changed' WHERE id='other'", [])?;
            s::grant_blob(tx, &sha, "story_public", Some("other"), None, &[])
        })
        .await
        .unwrap();
    check.verify(store, &cancel).await.unwrap();
    assert_ne!(before, check.stamp);
    for sql in [
        "UPDATE story SET title='Still the same ms' WHERE id='s'",
        "UPDATE person SET name='Z' WHERE id='y'",
        "UPDATE person SET kind='cast' WHERE id='y'",
        r#"UPDATE person SET meta_json='{"host":{"id":"m","aliases":["X"]}}' WHERE id='y'"#,
        "UPDATE event SET body='Bye'",
        "UPDATE event SET uid='shadow-test',origin_uid='evt-1'",
        "UPDATE event SET uid='syncevt-test',origin_uid='evt-1'",
        "UPDATE event SET uid='synccont-test',origin_uid='evt-1'",
        "UPDATE event SET origin_uid='evt-2'",
        "UPDATE event SET rev=rev+1",
        "DELETE FROM blob_visibility WHERE visibility_scope='global'",
        "grant",
        "remove_cast",
        "draft",
        "ack",
        "reasoning",
        "fence",
    ] {
        let mut check = chunk(&shelf).await;
        let sha = hash.clone();
        if sql == "reasoning" {
            shelf.settings(formats(1));
        } else {
            store
                .db
                .execute_write(move |tx| {
                    match sql {
                        "grant" => s::grant_blob(tx, &sha, "story_public", Some("s"), None, &[])?,
                        "remove_cast" => {
                            s::remove_cast_member(tx, "s", "y")?;
                        }
                        "draft" => s::insert_receipt(
                            tx,
                            "task",
                            "request",
                            "attempt",
                            s::GenerationTarget::Draft(&s::DraftReceipt {
                                channel: "scene".into(),
                                persona_id: Some("a".into()),
                                audience_ids: vec!["a".into()],
                                restore_generation: s::current_restore_generation(tx)?,
                            }),
                            r#"{"storyId":"s","text":"draft"}"#,
                        )?,
                        "ack" => s::ack_draft(tx, "request")?,
                        "fence" => {
                            s::bump_visibility_epoch(tx)?;
                        }
                        _ => tx.execute_batch(sql)?,
                    }
                    Ok(())
                })
                .await
                .unwrap();
        }
        assert_eq!(check.verify(store, &cancel).await.unwrap_err().code(), "EPUB_STALE_STORY", "{sql}");
    }
}
#[tokio::test]
async fn own_audience_and_valid_anchors_only_in_root_and_fork() {
    let shelf = Shelf::new().await;
    let sha = shelf.picture(false).await;
    shelf.event(1, "user", "Visible to all", json!({})).await;
    shelf.event(2, "illustration", "PROMPT", json!({"blobSha256":sha,"afterSeq":"1"})).await;
    for (i, after) in [json!("bad"), json!(null), json!(0), json!(-1), json!(99)].into_iter().enumerate() {
        shelf
            .event(3 + i as i64, "illustration", "PROMPT", json!({"blobSha256":sha,"afterSeq":after}))
            .await;
    }
    shelf
        .store
        .db
        .execute_write(move |tx| {
            tx.execute_batch(
                "INSERT INTO event_audience VALUES('s',2,'a');
            INSERT INTO story(id,title,persona_id,parent_id,fork_seq,fork_revision,clock_at,created_at,updated_at)
              VALUES('fork','Fork','a','s',7,100,0,0,0);
            DELETE FROM blob_visibility;",
            )?;
            for id in ["s", "fork"] {
                s::grant_blob(tx, &sha, "story_public", Some(id), None, &[])?;
            }
            Ok(())
        })
        .await
        .unwrap();
    for who in ["a", "b"] {
        shelf
            .store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE story SET persona_id=?", [who])?;
                Ok(())
            })
            .await
            .unwrap();
        for id in ["s", "fork"] {
            let p = shelf
                .preview(EpubPreviewInputV1 {
                    story_id: id.into(),
                    viewer_id: Some(who.into()),
                    include_illustrations: true,
                    ..Default::default()
                })
                .await;
            let count = usize::from(who == "a");
            assert_eq!(p.image_table.len(), count);
            assert_eq!(shelf.page(&p).items[0].image_refs.len(), count);
            assert_eq!(
                shelf
                    .store
                    .db
                    .execute_read(move |tx| Ok(outline::pictures(tx, id, None, 20, None)?.shots.len()))
                    .await
                    .unwrap(),
                count
            );
        }
    }
}

fn ask(include: bool) -> Ask {
    Ask {
        story_id: "s".into(),
        viewer_id: Some("a".into()),
        selected: None,
        include_illustrations: include,
        cover: None,
        title: None,
        author: None,
        reasoning: Default::default(),
    }
}
#[tokio::test]
async fn limits_apply_only_to_active_unique_images_and_individual_placements() {
    let shelf = Shelf::new().await;
    let hash = shelf.picture(false).await;
    let cover = hash.clone();
    shelf
        .store
        .db
        .execute_write(move |tx| {
            let mut ids = vec![hash.clone()];
            for n in 1..=2000 {
                let sha = format!("{n:064x}");
                tx.execute("INSERT INTO sync_blobs(sha256,mime_type,byte_len,created_at) VALUES(?,'image/png',1,0)", [&sha])?;
                s::grant_blob(tx, &sha, "global", None, None, &[])?;
                ids.push(sha);
            }
            insert(tx, 1, "user", "book", &json!({"attachments":&ids[..2000]}))?;
            assert_eq!(collect(tx, &ask(true))?.active().len(), 2000);
            insert(tx, 2, "user", "more", &json!({"attachments":[ids[2000]]}))?;
            assert_eq!(collect(tx, &ask(true)).err().unwrap().code(), "EPUB_IMAGE_LIMIT");
            assert!(collect(tx, &ask(false))?.active().is_empty());
            Ok(())
        })
        .await
        .unwrap();
    let p = shelf
        .preview(EpubPreviewInputV1 {
            cover_sha256: Some(cover.clone()),
            ..shelf.input()
        })
        .await;
    assert_eq!(p.cover_status, EpubCoverStatusV1::Valid);
    assert_eq!(p.image_table.len(), 1);
    assert_eq!(DISK_READS.lock().unwrap().iter().filter(|d| *d == shelf.home.path()).count(), 1);
    shelf
        .store
        .db
        .execute_write(move |tx| {
            tx.execute("DELETE FROM event", [])?;
            insert(tx, 1, "user", "book", &json!({"attachments":vec![&cover;2001]}))?;
            let book = collect(tx, &ask(true))?;
            assert_eq!(book.chapters[0].entries[0].images.len(), 2001);
            assert_eq!(book.active().len(), 1);
            for i in 2..=9 {
                insert(tx, i, "assistant", "more", &json!({"attachments":vec![&cover;6000]}))?;
            }
            assert_eq!(collect(tx, &ask(true)).err().unwrap().code(), "EPUB_PLACEMENT_LIMIT");
            assert!(collect(tx, &ask(false))?.active().is_empty());
            Ok(())
        })
        .await
        .unwrap();
}
#[tokio::test]
async fn caps_are_sql_bytes_and_illustration_prompts_are_not_prose() {
    let shelf = Shelf::new().await;
    shelf
        .store
        .db
        .execute_write(|tx| {
            insert(tx, 1, "user", "ok", &json!({}))?;
            insert(tx, 2, "illustration", "prompt", &json!({}))?;
            tx.execute("UPDATE event SET body=CAST(x'ff' AS TEXT) WHERE seq=2", [])?;
            assert_eq!(collect(tx, &ask(false))?.prose_blocks(), 1);
            for (seq, n) in [(1, 524288), (2, 65536)] {
                for delta in [0, 1] {
                    let meta = format!(r#"{{"x":"{}"}}"#, "a".repeat(n - 8 + delta));
                    tx.execute("UPDATE event SET meta_json=? WHERE seq=?", (meta, seq))?;
                    let result = collect(tx, &ask(false));
                    if delta == 0 {
                        result?;
                    } else {
                        assert_eq!(result.err().unwrap().code(), "EPUB_EVENT_TOO_LARGE");
                    }
                }
                tx.execute("UPDATE event SET meta_json='{}' WHERE seq=?", [seq])?;
            }
            tx.execute("UPDATE event SET actor_name=? WHERE seq=1", ["책".repeat(86)])?;
            assert_eq!(collect(tx, &ask(false)).err().unwrap().code(), "EPUB_EVENT_TOO_LARGE");
            tx.execute("UPDATE event SET actor_name=NULL,body=? WHERE seq=1", ["a".repeat(2097153)])?;
            assert_eq!(collect(tx, &ask(false)).err().unwrap().code(), "EPUB_EVENT_TOO_LARGE");
            tx.execute("UPDATE event SET kind='chapter',body=? WHERE seq=1", ["책".repeat(171)])?;
            assert_eq!(collect(tx, &ask(false)).err().unwrap().code(), "EPUB_CHAPTER_TOO_LARGE");
            Ok(())
        })
        .await
        .unwrap();
}
#[tokio::test]
async fn standard_writes_wait_for_the_actual_post_commit_rename() {
    use std::io::Write;
    let shelf = Shelf::new().await;
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("book.epub");
    let stage = sync_core::fs_confined::EpubDirectory::prepare(shelf.home.path(), tmp.path()).unwrap();
    let mut staged = stage.stage().unwrap();
    staged.writer().write_all(b"book").unwrap();
    let pending = staged.prepare_publish(&target).unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let db = shelf.store.db.clone();
    let task = tokio::spawn(async move {
        db.execute_control_write_with_post_commit_result(
            |_| Ok(()),
            move |_| {
                started.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                pending.publish()
            },
        )
        .await
        .unwrap()
        .1
        .unwrap()
    });
    ready.await.unwrap();
    let write = shelf.store.db.execute_write(move |tx| {
        assert_eq!(fs::read(target).unwrap(), b"book");
        s::bump_revision(tx)
    });
    tokio::pin!(write);
    tokio::select! {biased; result=&mut write=>panic!("passed rename {result:?}"),_=tokio::task::yield_now()=>{}}
    release.send(()).unwrap();
    task.await.unwrap();
    write.await.unwrap();
}

#[test]
fn publishing_keeps_other_processes_out_of_the_same_store() {
    use crate::diag::instance_lock::{InstanceLock, InstanceLockError};
    const ENV: &str = "SANDCASTLE_EPUB_TEST_LOCK_DIR";
    if let Some(path) = std::env::var_os(ENV) {
        assert!(matches!(InstanceLock::acquire(Path::new(&path)), Err(InstanceLockError::AlreadyRunning { .. })));
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let _owner = InstanceLock::acquire(tmp.path()).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .env(ENV, tmp.path())
        .args(["--exact", "epub::epub_tests::publishing_keeps_other_processes_out_of_the_same_store"])
        .output()
        .unwrap();
    assert!(
        child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
        "{child:?}"
    );
}

#[test]
fn verifier_rejects_corruption_before_publication() {
    use std::io::Write;
    let archive = |id: &str, src: &str| {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let package = format!(r#"<item id="nav" href="nav.xhtml"/><item id="{id}" href="text/chapter.xhtml"/><itemref idref="c"/>"#);
        let chapter = format!(r#"<img src="{src}"/>"#);
        for (file, body) in [
            ("mimetype", writer::MIMETYPE),
            ("META-INF/container.xml", r#"<rootfile full-path="OEBPS/package.opf"/>"#),
            ("OEBPS/nav.xhtml", r#"<a href="text/chapter.xhtml"/>"#),
            ("OEBPS/package.opf", &package),
            ("OEBPS/text/chapter.xhtml", &chapter),
        ] {
            zip.start_file(file, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    };
    for (id, src, reason) in [
        ("nav", "x", "DUPLICATE_ID"),
        ("x", "x", "BAD_SPINE"),
        ("c", "missing.png", "DANGLING"),
        ("c", "https://bad", "EXTERNAL_REF"),
        ("c", "file:///home/a", "LOCAL_PATH"),
        ("c", "x\x01", "CONTROL_CHAR"),
    ] {
        assert!(verify_epub_structure(archive(id, src)).unwrap_err().starts_with(reason), "{reason}");
    }
    let mut zip = archive("c", "x");
    zip.get_mut()[8] = 8;
    assert_eq!(verify_epub_structure(zip).unwrap_err(), "MIMETYPE_NOT_FIRST_STORED");
}
#[tokio::test]
async fn stale_pages_and_changed_image_reasons_never_reach_picker() {
    let shelf = Shelf::new().await;
    let sha = shelf.picture(false).await;
    shelf.event(1, "user", "entry", json!({"attachments":[sha]})).await;
    let file = shelf.home.path().join("blobs").join(&sha);
    let original = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    let p = shelf
        .preview(EpubPreviewInputV1 {
            include_illustrations: true,
            ..shelf.input()
        })
        .await;
    assert_eq!(p.broken_images[0].reason, EpubImageIssueReasonV1::Missing);
    let mut request = export_input(&p, true);
    request.acknowledged_broken_sha256s.clear();
    assert_eq!(
        pinned(&shelf.store.epub, &request, &Default::default()).err().unwrap().code(),
        "EPUB_PREVIEW_MISMATCH"
    );
    fs::write(&file, vec![0; original.len()]).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let err = export_to_path(
        &shelf.store,
        &shelf.store.epub,
        export_input(&p, true),
        tmp.path(),
        |_| async { panic!("picker") },
        &|_| {},
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "EPUB_IMAGES_CHANGED");
    fs::write(file, original).unwrap();
    let p = shelf.preview(shelf.input()).await;
    shelf.store.db.execute_write(s::bump_visibility_epoch).await.unwrap();
    assert_eq!(page_session(&shelf.store, &p.preview_id).await.err().unwrap().code(), "EPUB_STALE_STORY");
}
