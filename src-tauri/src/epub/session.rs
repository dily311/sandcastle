//! Previews wait in a small LRU. The single export in progress is pinned
//! outside it, and every state change, cancel included, happens under one lock.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use super::stamp::{EpubChangeStamp, EpubContentFingerprint};
use crate::ipc::epub_contract::{EpubCancelResultV1, EpubCoverCandidateV1, EpubCoverStatusV1, EpubImageIssueReasonV1, EpubPreviewEntryV1};

pub(crate) const MAX_IDLE_PREVIEWS: usize = 8;
pub(crate) const MAX_IDLE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_TERMINAL_IDS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum SessionState {
    Idle,
    PreviewReady,
    Picking,
    Writing,
    Finalizing,
    Publishing,
    Finished,
    Cancelled,
    Failed,
    UncertainBlocked,
}

/// What an image looked like when the preview inspected it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Inspected {
    Valid { mime: &'static str, width: u32, height: u32 },
    Broken(EpubImageIssueReasonV1),
}

#[derive(Clone)]
pub(crate) struct PreviewSession {
    pub id: String,
    pub story_id: String,
    pub viewer_id: Option<String>,
    pub selected: BTreeSet<i64>,
    pub include_illustrations: bool,
    pub cover: Option<String>,
    pub title: String,
    pub author: String,
    /// Results of every active image by sha256.
    pub inspected: BTreeMap<String, Inspected>,
    /// Registered mime of each converted image.
    pub converted: BTreeMap<String, String>,
    pub cover_status: EpubCoverStatusV1,
    pub placement_digest: String,
    pub stamp: EpubChangeStamp,
    pub fingerprint: EpubContentFingerprint,
    pub paged: bool,
    pub entries: Arc<Vec<EpubPreviewEntryV1>>,
    pub covers: Arc<Vec<EpubCoverCandidateV1>>,
    pub bytes: usize,
}

pub(crate) struct ActiveExport {
    pub session: PreviewSession,
    pub state: SessionState,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    idle: VecDeque<PreviewSession>,
    active: Option<ActiveExport>,
    terminal: VecDeque<(String, SessionState)>,
}

#[derive(Clone, Default)]
pub(crate) struct EpubSessionRegistry(Arc<Mutex<Inner>>);

/// Lives through the actor's post-commit callback even when IPC is dropped.
#[cfg(any(not(target_os = "android"), test))]
pub(super) struct ExportLease {
    pub registry: EpubSessionRegistry,
    pub id: String,
    pub _slot: crate::story_store::ExportSlot,
}
#[cfg(any(not(target_os = "android"), test))]
impl Drop for ExportLease {
    fn drop(&mut self) {
        let mut inner = self.registry.lock();
        if inner.active.as_ref().is_some_and(|a| a.session.id == self.id) {
            inner.active = None;
            EpubSessionRegistry::remember(&mut inner, &self.id, SessionState::Failed);
        }
    }
}

impl EpubSessionRegistry {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn insert(&self, session: PreviewSession) {
        let mut inner = self.lock();
        inner.idle.retain(|s| s.id != session.id);
        inner.idle.push_front(session);
        // Large previews are paged from a freshly validated snapshot.
        while inner.idle.len() > MAX_IDLE_PREVIEWS || inner.idle.iter().map(|s| s.bytes).sum::<usize>() > MAX_IDLE_BYTES {
            inner.idle.pop_back();
        }
    }

    /// Reads an idle preview and marks it most recently used.
    pub(crate) fn with<T>(&self, id: &str, f: impl FnOnce(&PreviewSession) -> T) -> Option<T> {
        let mut inner = self.lock();
        let at = inner.idle.iter().position(|s| s.id == id)?;
        let session = inner.idle.remove(at)?;
        let out = f(&session);
        inner.idle.push_front(session);
        Some(out)
    }

    /// Pins a preview for export. Only one export may run.
    pub(crate) fn begin(&self, id: &str) -> Result<(PreviewSession, Arc<AtomicBool>), &'static str> {
        let mut inner = self.lock();
        if inner.active.is_some() {
            return Err("EPUB_BUSY");
        }
        let at = inner.idle.iter().position(|s| s.id == id).ok_or("EPUB_PREVIEW_MISMATCH")?;
        let session = inner.idle.remove(at).ok_or("EPUB_PREVIEW_MISMATCH")?;
        let cancel = Arc::new(AtomicBool::new(false));
        inner.active = Some(ActiveExport {
            session: session.clone(),
            state: SessionState::Picking,
            cancel: cancel.clone(),
        });
        Ok((session, cancel))
    }

    /// Moves the export forward unless a cancel won first.
    pub(crate) fn advance(&self, id: &str, to: SessionState) -> bool {
        let mut inner = self.lock();
        let Some(active) = inner.active.as_mut().filter(|a| a.session.id == id) else {
            return false;
        };
        let allowed = matches!(
            (active.state, to),
            (SessionState::Picking, SessionState::Writing) | (SessionState::Writing, SessionState::Finalizing | SessionState::Publishing)
        );
        if allowed && !active.cancel.load(Ordering::SeqCst) {
            active.state = to;
        }
        allowed && active.state == to
    }

    #[cfg(test)]
    pub(crate) fn state(&self, id: &str) -> SessionState {
        let inner = self.lock();
        if let Some(active) = inner.active.as_ref().filter(|a| a.session.id == id) {
            return active.state;
        }
        if inner.idle.iter().any(|s| s.id == id) {
            return SessionState::PreviewReady;
        }
        inner.terminal.iter().find(|(t, _)| t == id).map_or(SessionState::Idle, |(_, s)| *s)
    }

    /// Ends the pinned export with a terminal state, returning the slot.
    pub(crate) fn end(&self, id: &str, state: SessionState) {
        let mut inner = self.lock();
        if inner.active.as_ref().is_some_and(|a| a.session.id == id) {
            inner.active = None;
        }
        Self::remember(&mut inner, id, state);
    }

    fn remember(inner: &mut Inner, id: &str, state: SessionState) {
        inner.terminal.retain(|(t, _)| t != id);
        inner.terminal.push_front((id.to_owned(), state));
        inner.terminal.truncate(MAX_TERMINAL_IDS);
    }

    pub(crate) fn cancel(&self, id: &str) -> EpubCancelResultV1 {
        let mut inner = self.lock();
        let mut result = EpubCancelResultV1::default();
        if let Some(active) = inner.active.as_mut().filter(|a| a.session.id == id) {
            match active.state {
                SessionState::Picking | SessionState::Writing | SessionState::PreviewReady => {
                    active.cancel.store(true, Ordering::SeqCst);
                    active.state = SessionState::Cancelled;
                    result.cancelled = true;
                }
                SessionState::Finalizing | SessionState::Publishing => result.already_publishing = true,
                SessionState::Finished => result.already_finished = true,
                SessionState::Cancelled => result.already_cancelled = true,
                SessionState::Idle | SessionState::Failed | SessionState::UncertainBlocked => {}
            }
            return result;
        }
        if let Some(at) = inner.idle.iter().position(|s| s.id == id) {
            inner.idle.remove(at);
            Self::remember(&mut inner, id, SessionState::Cancelled);
            result.cancelled = true;
            return result;
        }
        match inner.terminal.iter().find(|(t, _)| t == id).map(|(_, s)| *s) {
            Some(SessionState::Finished) => result.already_finished = true,
            Some(SessionState::Cancelled) => result.already_cancelled = true,
            _ => {}
        }
        result
    }
}
