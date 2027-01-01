//! A story given away as a book. Only scene prose the reader saw goes in, after
//! the same hidden-span scan as bookmark cards; pictures are authorized before
//! any byte is read; and the book is re-checked against the story as it is written.
mod book;
pub(crate) mod sanitize;
mod session;
mod stamp;
mod writer;

#[cfg(any(not(target_os = "android"), test))]
use std::path::PathBuf;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{atomic::Ordering, Arc},
};

use sha2::{Digest, Sha256};
use story_core::{self as s, StoryCoreError::Domain};
use sync_core::blobs::{self, BlobReadError};

pub(crate) use book::{collect, Ask, Book};
pub(crate) use sanitize::SanitizeOutcome;
pub(crate) use session::{EpubSessionRegistry, Inspected, PreviewSession, SessionState};
pub(crate) use stamp::{fingerprint, Epochs, EpubChangeStamp, EpubContentFingerprint};
pub(crate) use writer::{verify_epub_structure, BookMeta, EpubStreamWriter, Picture};

use crate::{
    image_pipeline::{self, BookImage, ImageError},
    ipc::epub_contract::*,
    story_store::StoryStore,
};

pub(crate) const MAX_PAGE_JSON_BYTES: usize = 65_536;
const MAX_IMAGE_REFS: usize = 32;
const LARGE_BOOK_BYTES: u64 = 200 * 1024 * 1024;
const STALE: s::StoryCoreError = Domain("EPUB_STALE_STORY");

#[cfg(test)]
static DISK_READS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub(crate) struct Prepared {
    pub book: Book,
    pub stamp: EpubChangeStamp,
    pub fingerprint: EpubContentFingerprint,
}

pub(crate) async fn prepare(store: &StoryStore, ask: Ask) -> s::Result<Prepared> {
    let epochs = Epochs::of(store);
    store
        .db
        .execute_read(move |tx| {
            let stamp = epochs.stamp(tx)?;
            let book = collect(tx, &ask)?;
            let fingerprint = fingerprint(tx, &book, &ask.reasoning)?;
            Ok(Prepared { book, stamp, fingerprint })
        })
        .await
}

pub(crate) enum ImageOutcome {
    Ready(BookImage, image_pipeline::ImageBudget),
    Broken(EpubImageIssueReasonV1),
}

/// Stage 3 for one active picture: the whole budget first, then the disk.
pub(crate) async fn inspect(dir: &Path, sha: &str, len: u64) -> s::Result<ImageOutcome> {
    let budget = image_pipeline::acquire(len, false).await.map_err(|_| Domain("EPUB_IO_ERROR"))?;
    let (dir, sha) = (dir.to_owned(), sha.to_owned());
    tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        DISK_READS.lock().unwrap().push(dir.clone());
        let raw = match blobs::read_exact_registered(&dir, &sha, len) {
            Ok(raw) => raw,
            Err(BlobReadError::Missing) => return Ok(ImageOutcome::Broken(EpubImageIssueReasonV1::Missing)),
            Err(BlobReadError::IntegrityMismatch) => return Ok(ImageOutcome::Broken(EpubImageIssueReasonV1::IntegrityMismatch)),
            Err(_) => return Err(Domain("EPUB_IO_ERROR")),
        };
        Ok(match image_pipeline::prepare_for_book(raw, &budget) {
            Ok(image) => ImageOutcome::Ready(image, budget),
            Err(ImageError::MemoryLimit) => ImageOutcome::Broken(EpubImageIssueReasonV1::MemoryLimit),
            Err(ImageError::UnsupportedFormat) => ImageOutcome::Broken(EpubImageIssueReasonV1::UnsupportedFormat),
            Err(ImageError::DecodeFailed) => ImageOutcome::Broken(EpubImageIssueReasonV1::DecodeFailed),
        })
    })
    .await
    .map_err(|_| Domain("EPUB_IO_ERROR"))?
}

fn decimal(value: &str) -> s::Result<i64> {
    if value.is_empty() || !value.strip_prefix('-').unwrap_or(value).bytes().all(|b| b.is_ascii_digit()) {
        return Err(s::INVALID);
    }
    value.parse().map_err(|_| s::INVALID)
}

fn opt_id(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn alt(language: &str, n: usize) -> String {
    if language == "ko" {
        format!("삽화 {n}")
    } else {
        format!("Illustration {n}")
    }
}

fn placement_digest(book: &Book) -> String {
    let mut hash = Sha256::new();
    for chapter in book.output_chapters() {
        for entry in &chapter.entries {
            book::field(&mut hash, &entry.seq.to_string());
            for &i in &entry.images {
                book::field(&mut hash, &book.candidates[i as usize].sha256);
            }
        }
    }
    format!("{:x}", hash.finalize())
}

pub(crate) async fn preview(store: &StoryStore, registry: &EpubSessionRegistry, input: EpubPreviewInputV1) -> s::Result<EpubPreviewV1> {
    let story_id = opt_id(Some(input.story_id)).ok_or(s::INVALID)?;
    let selected = match input.selected_chapter_seqs {
        Some(seqs) => Some(seqs.iter().map(|s| decimal(s)).collect::<s::Result<BTreeSet<_>>>()?),
        None => None,
    };
    if input.cover_sha256.as_deref().is_some_and(|c| !blobs::valid_hash(c)) {
        return Err(s::INVALID);
    }
    let ask = Ask {
        story_id: story_id.clone(),
        viewer_id: opt_id(input.viewer_id),
        selected,
        include_illustrations: input.include_illustrations,
        cover: input.cover_sha256,
        title: input.title_override,
        author: input.author_override,
        reasoning: store.settings.get().reasoning,
    };
    let viewer_id = ask.viewer_id.clone();
    let Prepared { book, stamp, fingerprint } = prepare(store, ask.clone()).await?;
    if ask.reasoning != store.settings.get().reasoning {
        return Err(STALE);
    }
    let mut warnings = book.warnings.clone();
    let mut inspected = BTreeMap::new();
    let mut broken = vec![];
    let mut converted = vec![];
    let mut converted_from = BTreeMap::new();
    let mut image_bytes: u64 = 0;
    for &i in &book.active() {
        let c = &book.candidates[i as usize];
        let found = match inspect(&store.data_dir, &c.sha256, c.byte_len).await? {
            ImageOutcome::Ready(image, _permit) => {
                image_bytes += image.bytes.len() as u64;
                if image.mime != c.mime_type {
                    warnings.push(EpubWarningV1::ImageConverted {
                        sha256: c.sha256.clone(),
                        from_mime: c.mime_type.clone(),
                        to_mime: image.mime.into(),
                    });
                    converted.push(EpubImageConversionV1 {
                        sha256: c.sha256.clone(),
                        from_mime: c.mime_type.clone(),
                        to_mime: image.mime.into(),
                        width: image.width,
                        height: image.height,
                    });
                    converted_from.insert(c.sha256.clone(), c.mime_type.clone());
                }
                Inspected::Valid {
                    mime: image.mime,
                    width: image.width,
                    height: image.height,
                }
            }
            ImageOutcome::Broken(reason) => {
                warnings.push(EpubWarningV1::BrokenImageSkipped {
                    sha256: c.sha256.clone(),
                    reason,
                });
                broken.push(EpubImageIssueV1 {
                    sha256: c.sha256.clone(),
                    reason,
                    source_seq: c.source_seq.to_string(),
                    chapter_seq: c.chapter_seq.to_string(),
                });
                Inspected::Broken(reason)
            }
        };
        inspected.insert(c.sha256.clone(), found);
    }
    let Pages {
        entries,
        covers,
        cover_status,
        image_table,
        text_bytes,
    } = pages(&book, &inspected);
    let estimated = text_bytes + image_bytes;
    if estimated > LARGE_BOOK_BYTES {
        warnings.push(EpubWarningV1::LargeBookWarning {
            estimated_bytes: estimated.to_string(),
        });
    }

    let block_reason = if book.prose_blocks() == 0 {
        Some("EMPTY_BOOK".to_owned())
    } else if cover_status == EpubCoverStatusV1::Broken {
        Some("EPUB_BROKEN_COVER".to_owned())
    } else {
        None
    };
    let preview_id = uuid::Uuid::new_v4().to_string();
    let chapters: Vec<_> = book
        .chapters
        .iter()
        .map(|c| EpubPreviewChapterV1 {
            seq: c.seq.to_string(),
            title: c.title.clone(),
            prose_count: c.prose_count,
            image_count: c.image_count,
            empty: c.prose_count == 0,
            selected: c.selected,
            virtual_opening: c.virtual_opening,
        })
        .collect();
    let cover = book.cover.map(|i| book.candidates[i as usize].sha256.clone());
    let inspected_bytes = inspected.len() * 384;
    let mut session = PreviewSession {
        id: preview_id.clone(),
        story_id: story_id.clone(),
        viewer_id: viewer_id.clone(),
        selected: book.chapters.iter().filter(|c| c.selected).map(|c| c.seq).collect(),
        include_illustrations: book.include_illustrations,
        cover: cover.clone(),
        title: book.title.clone(),
        author: book.author.clone(),
        inspected,
        converted: converted_from,
        cover_status,
        placement_digest: placement_digest(&book),
        stamp,
        fingerprint: fingerprint.clone(),
        bytes: json_len(&entries) + json_len(&covers) + inspected_bytes,
        paged: false,
        entries: Arc::new(entries),
        covers: Arc::new(covers),
    };
    if session.bytes > session::MAX_IDLE_BYTES {
        session.bytes = inspected_bytes;
        session.entries = Default::default();
        session.covers = Default::default();
        session.paged = true;
    }
    ChunkCheck {
        ask,
        stamp,
        fingerprint: fingerprint.clone(),
    }
    .verify(store, &Default::default())
    .await?;
    registry.insert(session);
    Ok(EpubPreviewV1 {
        preview_id,
        story_id,
        viewer_id,
        sanitized_title: book.title.clone(),
        sanitized_author: book.author.clone(),
        selected_chapter_count: book.chapters.iter().filter(|c| c.selected).count() as u32,
        output_chapter_count: book.output_chapters().count() as u32,
        total_entries: book.prose_blocks() as u32,
        sanitize_budget_dropped_count: book.dropped,
        estimated_bytes: estimated.to_string(),
        can_export: block_reason.is_none(),
        block_reason,
        chapters,
        image_table,
        warnings,
        broken_images: broken,
        converted_images: converted,
        cover_sha256: cover,
        cover_status,
        visibility_epoch: fingerprint.visibility_epoch.map(|v| v.to_string()),
        restore_generation: fingerprint.restore_generation.map(|v| v.to_string()),
    })
}

struct Pages {
    entries: Vec<EpubPreviewEntryV1>,
    covers: Vec<EpubCoverCandidateV1>,
    cover_status: EpubCoverStatusV1,
    image_table: Vec<EpubImageRefV1>,
    text_bytes: u64,
}
fn pages(book: &Book, inspected: &BTreeMap<String, Inspected>) -> Pages {
    let status = |sha: &str| match inspected.get(sha) {
        Some(Inspected::Valid { .. }) => EpubCoverStatusV1::Valid,
        Some(Inspected::Broken(_)) => EpubCoverStatusV1::Broken,
        None => EpubCoverStatusV1::Unchecked,
    };
    let dims = |sha: &str| match inspected.get(sha) {
        Some(Inspected::Valid { mime, width, height }) => (Some(*mime), Some(*width), Some(*height)),
        _ => (None, None, None),
    };
    let mut table_of = BTreeMap::new();
    let image_table: Vec<_> = book
        .active()
        .into_iter()
        .enumerate()
        .map(|(index, i)| {
            let c = &book.candidates[i as usize];
            table_of.insert(i, index as u32);
            let (mime, width, height) = dims(&c.sha256);
            EpubImageRefV1 {
                index: index as u32,
                sha256: c.sha256.clone(),
                mime_type: mime.map_or(c.mime_type.clone(), str::to_owned),
                status: status(&c.sha256),
                width,
                height,
            }
        })
        .collect();
    let covers: Vec<_> = book
        .candidates
        .iter()
        .map(|c| {
            let (mime, width, height) = dims(&c.sha256);
            EpubCoverCandidateV1 {
                sha256: c.sha256.clone(),
                source_seq: c.source_seq.to_string(),
                chapter_seq: c.chapter_seq.to_string(),
                mime_type: mime.map_or(c.mime_type.clone(), str::to_owned),
                width,
                height,
                is_story_cover: c.is_story_cover,
                status: status(&c.sha256),
            }
        })
        .collect();
    let mut text_bytes: u64 = 0;
    let mut entries = vec![];
    for chapter in book.output_chapters() {
        for e in &chapter.entries {
            let refs: Vec<u32> = e.images.iter().filter_map(|i| table_of.get(i).copied()).collect();
            text_bytes += serde_json::to_string(&e.blocks).map_or(0, |j| j.len() as u64);
            let refs_len = refs.len();
            entries.push(EpubPreviewEntryV1 {
                seq: e.seq.to_string(),
                chapter_seq: e.chapter_seq.to_string(),
                kind: e.kind,
                blocks: e.blocks.clone(),
                omitted_placement_count: refs.len().saturating_sub(MAX_IMAGE_REFS) as u32,
                image_refs: refs.into_iter().take(MAX_IMAGE_REFS).collect(),
                omitted_block_count: 0,
                truncated: refs_len > MAX_IMAGE_REFS,
            });
        }
    }

    let cover_status = book.cover.map_or(EpubCoverStatusV1::Unchecked, |i| status(&book.candidates[i as usize].sha256));
    Pages {
        entries,
        covers,
        cover_status,
        image_table,
        text_bytes,
    }
}

/// Never serve a cached page to a different viewer or after a grant change.
pub(crate) async fn page_session(store: &StoryStore, id: &str) -> s::Result<PreviewSession> {
    let mut session = store.epub.with(id, Clone::clone).ok_or(STALE)?;
    let ask = ask_of(&session, store.settings.get().reasoning);
    if session.paged {
        let fresh = prepare(store, ask).await.map_err(|e| match e {
            Domain(_) => STALE,
            other => other,
        })?;
        if fresh.fingerprint != session.fingerprint {
            return Err(STALE);
        }
        let pages = pages(&fresh.book, &session.inspected);
        session.entries = Arc::new(pages.entries);
        session.covers = Arc::new(pages.covers);
    } else {
        ChunkCheck {
            ask,
            stamp: session.stamp,
            fingerprint: session.fingerprint.clone(),
        }
        .verify(store, &Default::default())
        .await?;
    }
    Ok(session)
}
fn json_len<T: serde::Serialize>(value: &T) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |v| v.len())
}

/// Whole entries while the page fits. A first entry too large keeps only its complete leading blocks.
pub(crate) fn entries_page(session: &PreviewSession, cursor: Option<String>, limit: u32) -> s::Result<EpubEntriesPageV1> {
    let after = cursor.as_deref().map(decimal).transpose()?;
    let limit = limit.clamp(1, 200) as usize;
    let preview_id = &session.id;
    Ok({
        let offset = session
            .entries
            .partition_point(|e| after.is_some_and(|a| e.seq.parse::<i64>().is_ok_and(|seq| seq <= a)));
        let rest = &session.entries[offset..];
        let mut page = EpubEntriesPageV1 {
            preview_id: preview_id.to_owned(),
            items: vec![],
            next_cursor: Some(i64::MIN.to_string()),
            total: session.entries.len() as u32,
        };
        let mut size = json_len(&page);
        for entry in rest.iter().take(limit) {
            let cost = json_len(entry) + 1;
            if size + cost <= MAX_PAGE_JSON_BYTES {
                size += cost;
                page.items.push((*entry).clone());
                continue;
            }
            if page.items.is_empty() {
                let mut cut = (*entry).clone();
                cut.truncated = true;
                let blocks = std::mem::take(&mut cut.blocks);
                cut.omitted_block_count = blocks.len() as u32;
                let mut used = size + json_len(&cut) + 1;
                for block in blocks {
                    used += json_len(&block) + 1;
                    if used > MAX_PAGE_JSON_BYTES {
                        break;
                    }
                    cut.blocks.push(block);
                    cut.omitted_block_count -= 1;
                }
                page.items.push(cut);
            }
            break;
        }
        page.next_cursor = (page.items.len() < rest.len()).then(|| page.items.last().map(|e| e.seq.clone())).flatten();
        page
    })
}

pub(crate) fn covers_page(session: &PreviewSession, cursor: Option<u32>, limit: u32) -> s::Result<EpubCoversPageV1> {
    let start = cursor.unwrap_or(0) as usize;
    let limit = limit.clamp(1, 100) as usize;
    let preview_id = &session.id;
    Ok({
        let items: Vec<_> = session.covers.iter().skip(start).take(limit).cloned().collect();
        let end = start + items.len();
        EpubCoversPageV1 {
            preview_id: preview_id.to_owned(),
            next_cursor: (end < session.covers.len()).then_some(end as u32),
            total: session.covers.len() as u32,
            items,
        }
    })
}

/// One chunk's check: cancel, fence, then the cheap stamp, and the fingerprint only when the stamp moved.
pub(crate) struct ChunkCheck {
    pub ask: Ask,
    pub fingerprint: EpubContentFingerprint,
    pub stamp: EpubChangeStamp,
}
impl ChunkCheck {
    pub(crate) async fn verify(&mut self, store: &StoryStore, cancel: &std::sync::atomic::AtomicBool) -> s::Result<()> {
        if cancel.load(Ordering::SeqCst) {
            return Err(Domain("EPUB_CANCELLED"));
        }
        let epochs = Epochs::of(store);
        let mut ask = self.ask.clone();
        ask.reasoning = store.settings.get().reasoning;
        let (prev, expected) = (self.stamp, self.fingerprint.clone());
        self.stamp = store.db.execute_read(move |tx| check_in_tx(tx, &epochs, &ask, prev, &expected)).await?;
        Ok(())
    }
}

pub(crate) fn check_in_tx(
    tx: &s::StoryTransaction<'_>,
    epochs: &Epochs,
    ask: &Ask,
    prev: EpubChangeStamp,
    expected: &EpubContentFingerprint,
) -> s::Result<EpubChangeStamp> {
    let fence = s::VisibilityFence::capture(tx)?;
    if fence.visibility_epoch != expected.visibility_epoch || fence.restore_generation != expected.restore_generation {
        return Err(STALE);
    }
    let now = epochs.stamp(tx)?;
    if now == prev {
        return Ok(now);
    }
    verify_content(tx, ask, expected)?;
    Ok(now)
}
fn verify_content(tx: &s::StoryTransaction<'_>, ask: &Ask, expected: &EpubContentFingerprint) -> s::Result<()> {
    let book = collect(tx, ask).map_err(|e| match e {
        Domain(_) => STALE,
        other => other,
    })?;
    if fingerprint(tx, &book, &ask.reasoning)? != *expected {
        return Err(STALE);
    }
    Ok(())
}

pub(crate) type Progress<'a> = &'a (dyn Fn(EpubProgressV1) + Send + Sync);

fn cancelled() -> EpubExportResultV1 {
    EpubExportResultV1 {
        outcome: EpubExportOutcomeV1::Cancelled {
            partial_uri: None,
            partial_deleted: true,
            delete_error: None,
            recovery_persisted: false,
        },
    }
}
#[cfg(any(not(target_os = "android"), test))]
fn failed(code: &str, uri: Option<String>) -> EpubExportResultV1 {
    EpubExportResultV1 {
        outcome: EpubExportOutcomeV1::Failed {
            code: code.into(),
            uri,
            partial: false,
            partial_deleted: true,
            recovery_persisted: false,
        },
    }
}

/// Checks before anything is written: the input must be the preview the user saw.
fn pinned(registry: &EpubSessionRegistry, input: &EpubExportInputV1, reasoning: &crate::app_settings::ReasoningSettingsV1) -> s::Result<PreviewSession> {
    let session = registry.with(&input.preview_id, Clone::clone).ok_or(Domain("EPUB_PREVIEW_MISMATCH"))?;
    let selected = input.selected_chapter_seqs.iter().map(|s| decimal(s)).collect::<s::Result<BTreeSet<_>>>()?;
    let clean = |raw: &str| match sanitize::sanitize_line(raw, reasoning, 300) {
        SanitizeOutcome::Ok(text) => Some(text),
        SanitizeOutcome::BudgetExceeded => None,
    };
    if session.story_id != input.story_id.trim()
        || session.viewer_id != opt_id(input.viewer_id.clone())
        || session.selected != selected
        || session.include_illustrations != input.include_illustrations
        || session.cover != input.cover_sha256
        || clean(&input.title).as_ref() != Some(&session.title)
        || clean(&input.author).as_ref() != Some(&session.author)
    {
        return Err(Domain("EPUB_PREVIEW_MISMATCH"));
    }
    let expected = crate::ipc::fence(input.expected_visibility_epoch.clone(), input.expected_restore_generation.clone()).map_err(|_| s::INVALID)?;
    if expected.visibility_epoch.is_some_and(|v| Some(v) != session.fingerprint.visibility_epoch)
        || expected.restore_generation.is_some_and(|v| Some(v) != session.fingerprint.restore_generation)
    {
        return Err(STALE);
    }
    if session.cover_status == EpubCoverStatusV1::Broken {
        return Err(Domain("EPUB_BROKEN_COVER"));
    }
    let broken: BTreeSet<&str> = session
        .inspected
        .iter()
        .filter(|(_, i)| matches!(i, Inspected::Broken(_)))
        .map(|(sha, _)| sha.as_str())
        .collect();
    let converted: BTreeSet<&str> = session.converted.keys().map(String::as_str).collect();
    if broken != input.acknowledged_broken_sha256s.iter().map(String::as_str).collect()
        || converted != input.acknowledged_converted_sha256s.iter().map(String::as_str).collect()
    {
        return Err(Domain("EPUB_PREVIEW_MISMATCH"));
    }
    Ok(session)
}

fn ask_of(session: &PreviewSession, reasoning: crate::app_settings::ReasoningSettingsV1) -> Ask {
    Ask {
        story_id: session.story_id.clone(),
        viewer_id: session.viewer_id.clone(),
        selected: Some(session.selected.clone()),
        include_illustrations: session.include_illustrations,
        cover: session.cover.clone(),
        title: Some(session.title.clone()),
        author: Some(session.author.clone()),
        reasoning,
    }
}

pub(crate) fn file_name(title: &str) -> String {
    let base: String = title
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control())
        .take(80)
        .collect();
    let base = base.trim().trim_end_matches('.');
    format!("{}.epub", if base.is_empty() { "story" } else { base })
}

/// Builds and verifies the book in staging. Every error here precedes the picker.
pub(crate) async fn build(
    store: &StoryStore,
    session: &PreviewSession,
    cancel: &std::sync::atomic::AtomicBool,
    cache_dir: &Path,
    progress: Progress<'_>,
) -> s::Result<sync_core::fs_confined::EpubStagedFile> {
    let reasoning = store.settings.get().reasoning;
    let ask = ask_of(session, reasoning);
    let fresh = prepare(store, ask.clone()).await.map_err(|e| match e {
        Domain("VALIDATION_ERROR" | "STORY_NOT_FOUND" | "EPUB_UNAUTHORIZED_COVER") => STALE,
        other => other,
    })?;
    if fresh.fingerprint != session.fingerprint {
        return Err(STALE);
    }
    let book = fresh.book;
    if placement_digest(&book) != session.placement_digest {
        return Err(STALE);
    }
    if book.prose_blocks() == 0 {
        return Err(Domain("EPUB_EMPTY_BOOK"));
    }
    let mut check = ChunkCheck {
        ask,
        fingerprint: session.fingerprint.clone(),
        stamp: session.stamp,
    };
    let (data, cache) = (store.data_dir.clone(), cache_dir.to_owned());
    let staging = tokio::task::spawn_blocking(move || sync_core::fs_confined::EpubDirectory::prepare(&data, &cache))
        .await
        .map_err(|_| Domain("EPUB_IO_ERROR"))?
        .map_err(|_| Domain("EPUB_IO_ERROR"))?;
    let mut staged = staging.stage().map_err(|_| Domain("EPUB_IO_ERROR"))?;
    let io = |_| Domain("EPUB_IO_ERROR");
    let meta = BookMeta {
        identifier: format!("urn:uuid:{}", uuid::Uuid::new_v4()),
        title: if book.title.is_empty() {
            (if book.language == "ko" { "제목 없음" } else { "Untitled" }).to_owned()
        } else {
            book.title.clone()
        },
        author: book.author.clone(),
        language: book.language.to_owned(),
        modified: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    };
    let total = book.output_chapters().count() as u32;
    let id = session.id.clone();
    let tick = |phase: &str, done: u32, total: u32| {
        progress(EpubProgressV1 {
            preview_id: id.clone(),
            phase: phase.into(),
            done,
            total,
        })
    };
    let mut out = EpubStreamWriter::new(staged.writer(), meta).map_err(io)?;
    let mut shown = 0;
    for (done, chapter) in book.output_chapters().enumerate() {
        check.verify(store, cancel).await?;
        tick("chapters", done as u32, total);
        let title = if chapter.title.is_empty() {
            if book.language == "ko" {
                format!("{}장", done + 1)
            } else {
                format!("Chapter {}", done + 1)
            }
        } else {
            chapter.title.clone()
        };
        let entries = chapter.entries.iter().map(|e| {
            let pictures = e
                .images
                .iter()
                .filter_map(|&i| {
                    let sha = &book.candidates[i as usize].sha256;
                    match session.inspected.get(sha) {
                        Some(Inspected::Valid { mime, .. }) => {
                            shown += 1;
                            Some(Picture {
                                href: writer::image_name(sha, mime),
                                alt: alt(book.language, shown),
                            })
                        }
                        _ => None,
                    }
                })
                .collect();
            (e.blocks.as_slice(), pictures)
        });
        out.chapter(&title, entries).map_err(io)?;
    }
    let active = book.active();
    for (done, &i) in active.iter().enumerate() {
        let c = &book.candidates[i as usize];
        let is_cover = book.cover == Some(i);
        let changed = if is_cover {
            Domain("EPUB_BROKEN_COVER")
        } else {
            Domain("EPUB_IMAGES_CHANGED")
        };
        tick("images", done as u32, active.len() as u32);
        check.verify(store, cancel).await?;
        match (session.inspected.get(&c.sha256), inspect(&store.data_dir, &c.sha256, c.byte_len).await?) {
            (Some(Inspected::Broken(prior)), ImageOutcome::Broken(now)) if prior == &now => {}
            (Some(Inspected::Valid { mime, width, height }), ImageOutcome::Ready(image, _permit))
                if (image.mime, image.width, image.height) == (*mime, *width, *height) =>
            {
                out.image(&c.sha256, image.mime, &image.bytes, is_cover).map_err(io)?;
            }
            _ => return Err(changed),
        }
    }
    check.verify(store, cancel).await?;
    out.finish().map_err(io)?;
    tick("verify", 0, 1);
    verify_epub_structure(staged.reader().map_err(|_| Domain("EPUB_IO_ERROR"))?).map_err(|_| Domain("EPUB_IO_ERROR"))?;
    Ok(staged)
}

/// Where a finished book goes on Windows: a picked path, published only after the story is checked once more.
#[cfg(any(not(target_os = "android"), test))]
pub(crate) async fn export_to_path<F, Fut>(
    store: &StoryStore,
    registry: &EpubSessionRegistry,
    input: EpubExportInputV1,
    cache_dir: &Path,
    pick: F,
    progress: Progress<'_>,
) -> s::Result<EpubExportResultV1>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = s::Result<Option<PathBuf>>>,
{
    if store.android_write_gate.has_active_export() {
        return Err(Domain("EPUB_BUSY"));
    }
    let reasoning = store.settings.get().reasoning;
    let session = pinned(registry, &input, &reasoning)?;
    let slot = store.begin_export().await?;
    let (session, cancel) = registry.begin(&session.id).map_err(Domain)?;
    let id = session.id.clone();
    let lease = Arc::new(session::ExportLease {
        registry: registry.clone(),
        id: id.clone(),
        _slot: slot,
    });
    let result = export_pinned(store, lease.clone(), &session, &cancel, cache_dir, pick, progress).await;
    let end = match &result {
        Ok(EpubExportResultV1 {
            outcome: EpubExportOutcomeV1::Saved { .. } | EpubExportOutcomeV1::SavedSyncWarning { .. },
        }) => SessionState::Finished,
        Ok(EpubExportResultV1 {
            outcome: EpubExportOutcomeV1::Cancelled { .. },
        }) => SessionState::Cancelled,
        Ok(EpubExportResultV1 {
            outcome: EpubExportOutcomeV1::SavedUncertainState { .. },
        }) => SessionState::UncertainBlocked,
        Err(Domain("EPUB_CANCELLED")) => SessionState::Cancelled,
        _ => SessionState::Failed,
    };
    registry.end(&id, end);
    drop(lease);
    match result {
        Err(Domain("EPUB_CANCELLED")) => Ok(cancelled()),
        other => other,
    }
}

#[cfg(any(not(target_os = "android"), test))]
async fn export_pinned<F, Fut>(
    store: &StoryStore,
    lease: Arc<session::ExportLease>,
    session: &PreviewSession,
    cancel: &Arc<std::sync::atomic::AtomicBool>,
    cache_dir: &Path,
    pick: F,
    progress: Progress<'_>,
) -> s::Result<EpubExportResultV1>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = s::Result<Option<PathBuf>>>,
{
    let store = store.operation().await;
    let staged = build(&store, session, cancel, cache_dir, progress).await?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled());
    }
    let registry = &lease.registry;
    let Some(dest) = pick(file_name(&session.title)).await? else {
        return Ok(cancelled());
    };
    let uri = dest.to_string_lossy().into_owned();
    if !registry.advance(&session.id, SessionState::Writing) {
        return Ok(cancelled());
    }
    let target = dest.clone();
    let pending = match tokio::task::spawn_blocking(move || staged.prepare_publish(&target)).await {
        Ok(Ok(pending)) => pending,
        _ => return Ok(failed("EPUB_IO_ERROR", Some(uri))),
    };
    let guard = match store.publish_guard().await {
        Ok(guard) => guard,
        Err(e) => return Ok(failed(e.code(), Some(uri))),
    };
    let ask = ask_of(session, store.settings.get().reasoning);
    let expected = session.fingerprint.clone();
    let publishing = lease.clone();
    let published = store
        .db
        .execute_control_write_with_post_commit_result(
            move |tx| {
                verify_content(tx, &ask, &expected)?;
                if !publishing.registry.advance(&publishing.id, SessionState::Publishing) {
                    return Err(Domain("EPUB_CANCELLED"));
                }
                Ok(())
            },
            move |_| {
                let _settings = guard;
                let result = pending.publish();
                lease
                    .registry
                    .end(&lease.id, if result.is_ok() { SessionState::Finished } else { SessionState::Failed });
                result
            },
        )
        .await;
    Ok(match published {
        Ok((_, Ok(sync_core::fs_confined::EpubPublishOutcome::Published))) => EpubExportResultV1 {
            outcome: EpubExportOutcomeV1::Saved { path_or_uri: uri },
        },
        Ok((_, Ok(sync_core::fs_confined::EpubPublishOutcome::PublishedSyncWarning))) => EpubExportResultV1 {
            outcome: EpubExportOutcomeV1::SavedSyncWarning { path_or_uri: uri },
        },
        Ok((_, Err(_))) => failed("EPUB_IO_ERROR", Some(uri)),
        Err(Domain("EPUB_CANCELLED")) => cancelled(),
        Err(e) => failed(e.code(), Some(uri)),
    })
}

/// Once the picker opens, a blocking job owns the document and reservation
/// independently of the lifetime of the IPC response.
#[cfg(target_os = "android")]
pub(crate) async fn export_to_android(
    store: &StoryStore,
    registry: &EpubSessionRegistry,
    input: EpubExportInputV1,
    cache_dir: &Path,
    progress: Progress<'_>,
) -> s::Result<EpubExportResultV1> {
    if store.android_write_gate.has_active_export() {
        return Err(Domain("EPUB_BUSY"));
    }
    let session = pinned(registry, &input, &store.settings.get().reasoning)?;
    let slot = store.begin_export().await?;
    let (session, cancel) = registry.begin(&session.id).map_err(Domain)?;
    let op = store.operation().await;
    let staged = match build(&op, &session, &cancel, cache_dir, progress).await {
        Ok(staged) => staged,
        Err(Domain("EPUB_CANCELLED")) => {
            registry.end(&session.id, SessionState::Cancelled);
            return Ok(cancelled());
        }
        Err(e) => {
            registry.end(&session.id, SessionState::Failed);
            return Err(e);
        }
    };
    let registry = registry.clone();
    tokio::task::spawn_blocking(move || {
        let result = android_save(&op, &registry, &session, &cancel, staged, slot);
        let end = match result.as_ref().ok().map(|r| &r.outcome) {
            Some(EpubExportOutcomeV1::Saved { .. } | EpubExportOutcomeV1::SavedSyncWarning { .. }) => SessionState::Finished,
            Some(EpubExportOutcomeV1::Cancelled { .. }) => SessionState::Cancelled,
            Some(EpubExportOutcomeV1::SavedUncertainState { .. }) => SessionState::UncertainBlocked,
            _ => SessionState::Failed,
        };
        registry.end(&session.id, end);
        result
    })
    .await
    .map_err(|_| Domain("EPUB_IO_ERROR"))?
}

#[cfg(target_os = "android")]
fn android_save(
    store: &StoryStore,
    registry: &EpubSessionRegistry,
    session: &PreviewSession,
    cancel: &std::sync::atomic::AtomicBool,
    mut staged: sync_core::fs_confined::EpubStagedFile,
    slot: crate::story_store::ExportSlot,
) -> s::Result<EpubExportResultV1> {
    use crate::android_bridge::{self as saf, SafCreation};
    use std::io::{Read, Seek, SeekFrom};

    let mut reader = staged.reader().map_err(|_| Domain("EPUB_IO_ERROR"))?;
    let bytes = reader.seek(SeekFrom::End(0))?;
    reader.rewind()?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled());
    }
    let uri = match saf::epub_create(&file_name(&session.title), bytes).map_err(Domain)? {
        SafCreation::Done(done) => return Ok(EpubExportResultV1 { outcome: done.outcome }),
        SafCreation::Open { uri } => uri,
    };
    let runtime = tokio::runtime::Handle::current();
    let mut reservation = None;
    let write = || -> s::Result<saf::SafCompletion> {
        if !registry.advance(&session.id, SessionState::Writing) {
            return Err(Domain("EPUB_CANCELLED"));
        }
        let epochs = Epochs::of(store);
        let ask = ask_of(session, store.settings.get().reasoning);
        let (stamp, expected) = (session.stamp, session.fingerprint.clone());
        reservation = Some(runtime.block_on(store.reserve_android(slot, move |tx| check_in_tx(tx, &epochs, &ask, stamp, &expected).map(drop)))?);
        let mut check = ChunkCheck {
            ask: ask_of(session, store.settings.get().reasoning),
            fingerprint: session.fingerprint.clone(),
            stamp,
        };
        let mut chunk = vec![0; 1024 * 1024];
        let mut remaining = bytes;
        loop {
            let n = remaining.min(chunk.len() as u64) as usize;
            reader.read_exact(&mut chunk[..n]).map_err(|_| Domain("EPUB_IO_ERROR"))?;
            remaining -= n as u64;
            runtime.block_on(check.verify(store, cancel))?;
            let last = remaining == 0;
            // Same lock as epub_cancel_v1. Kotlin must still durably enter
            // Finalizing before handing any byte of this chunk to the provider.
            if last && !registry.advance(&session.id, SessionState::Finalizing) {
                return Err(Domain("EPUB_CANCELLED"));
            }
            match saf::epub_write(&uri, &chunk[..n], last).map_err(Domain)? {
                Some(done) => return Ok(done),
                None if last => return Err(Domain("EPUB_IO_ERROR")),
                None => {}
            }
        }
    };
    // Even a failed reserve, read, or verification after picking needs cleanup.
    // The bridge alone decides whether deletion is still safe.
    let done = write().or_else(|e| saf::epub_abort(&uri, e.code()).map_err(Domain));
    if let Some(lease) = reservation {
        if done.as_ref().map_or(true, |d| d.watching) {
            saf::epub_watch(lease);
        }
    }
    Ok(EpubExportResultV1 { outcome: done?.outcome })
}

#[cfg(test)]
#[path = "epub_tests.rs"]
mod epub_tests;
