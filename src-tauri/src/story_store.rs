use crate::lifecycle::{LifecycleController, ResourceDrainFn, ResourceDrainOutcome, SHUTDOWN_DEADLINE};
use provider_core::{PlatformSecretStore, SecretStore};
use std::sync::atomic::AtomicBool;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, OnceLock, Weak,
    },
    time::Instant,
};
use story_core::{Result, StoryDbActor};
use story_core::{StoryCoreError::Domain, WriteClass};
use task_core::{ShutdownDrainOutcome, TaskManager};
use tokio::sync::{Mutex, OwnedRwLockReadGuard, RwLock};

#[derive(Clone, Default)]
pub(crate) struct AndroidWriteGate {
    active: Arc<AtomicBool>,
    exporting: Arc<AtomicBool>,
}
impl AndroidWriteGate {
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }
    pub(crate) fn has_active_export(&self) -> bool {
        self.exporting.load(Ordering::SeqCst)
    }
}

pub(crate) struct ExportSlot(AndroidWriteGate);
impl Drop for ExportSlot {
    fn drop(&mut self) {
        self.0.exporting.store(false, Ordering::SeqCst);
    }
}

/// Move the entire lease to the join watcher if a worker outlives its timeout.
/// The actor owns it through commit; even a dropped response releases the lease.
pub(crate) struct AndroidReservationLease {
    slot: ExportSlot,
    _settings: OwnedRwLockReadGuard<()>,
    store: StoryStore,
    runtime: tokio::runtime::Handle,
}
impl Drop for AndroidReservationLease {
    fn drop(&mut self) {
        self.slot.0.active.store(false, Ordering::SeqCst);
        let store = self.store.clone();
        self.runtime.spawn(async move {
            let _ = crate::media::resume_pending_attachments(&store).await;
        });
    }
}

// Entry points for the platform publishers in the next slice.
#[cfg_attr(not(test), allow(dead_code))]
impl StoryStore {
    pub(crate) async fn publish_guard(&self) -> Result<OwnedRwLockReadGuard<()>> {
        let guard = self.epub_settings_gate.clone().read_owned().await;
        if crate::data_reset::pending(&self.data_dir)? {
            return Err(Domain("EPUB_WRITE_IN_PROGRESS"));
        }
        Ok(guard)
    }
    pub(crate) async fn begin_export(&self) -> Result<ExportSlot> {
        let _guard = self.publish_guard().await?;
        self.android_write_gate
            .exporting
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| Domain("EPUB_BUSY"))?;
        Ok(ExportSlot(self.android_write_gate.clone()))
    }
    pub(crate) async fn reserve_android(
        &self,
        slot: ExportSlot,
        verify: impl FnOnce(&story_core::StoryTransaction<'_>) -> Result<()> + Send + 'static,
    ) -> Result<AndroidReservationLease> {
        let settings = self.publish_guard().await?;
        let store = self.operation().await;
        let runtime = tokio::runtime::Handle::current();
        let (_, lease) = self
            .db
            .execute_control_write_with_post_commit_result(verify, move |_| {
                slot.0.active.store(true, Ordering::SeqCst);
                AndroidReservationLease {
                    slot,
                    _settings: settings,
                    store,
                    runtime,
                }
            })
            .await?;
        Ok(lease)
    }
}

#[derive(Clone, Default)]
pub(crate) struct MaintenanceGate {
    pub(crate) lock: Arc<RwLock<()>>,
    pub(crate) generation: Arc<AtomicU64>,
    #[cfg(test)]
    pub(crate) checkpoint: Option<task_core::FailpointHook>,
}
impl MaintenanceGate {
    pub(crate) fn current(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

pub struct StoreMutationHook(pub Arc<crate::app_settings::AppSettingsService>);

impl StoreMutationHook {
    pub fn note_committed(&self, tx: &story_core::StoryTransaction<'_>, event: &story_core::EventRecord) -> Result<()> {
        if self.0.get().remembers() {
            memory_core::apply_event_notes(tx, event)?;
        }
        Ok(())
    }
}

impl story_core::EventMutationHook for StoreMutationHook {
    fn before_body_edit(
        &self,
        tx: &story_core::StoryTransaction<'_>,
        ctx: &story_core::MutationContext<'_>,
        old: &story_core::EventRecord,
        body: &str,
    ) -> Result<bool> {
        memory_core::MemoryMutationHook.before_body_edit(tx, ctx, old, body)
    }
    fn story_purged(&self, tx: &story_core::StoryTransaction<'_>, story_id: &str) -> Result<()> {
        memory_core::MemoryMutationHook.story_purged(tx, story_id)
    }
    fn chapter_split(&self, tx: &story_core::StoryTransaction<'_>, story_id: &str, after_seq: i64, chapter_seq: i64) -> Result<u32> {
        memory_core::MemoryMutationHook.chapter_split(tx, story_id, after_seq, chapter_seq)
    }
    fn before_event_mutated(&self, tx: &story_core::StoryTransaction<'_>, ctx: &story_core::MutationContext<'_>) -> Result<()> {
        memory_core::MemoryMutationHook.before_event_mutated(tx, ctx)
    }
    fn after_event_mutated(&self, tx: &story_core::StoryTransaction<'_>, ctx: &story_core::MutationContext<'_>) -> Result<()> {
        memory_core::MemoryMutationHook.after_event_mutated_with_notes(tx, ctx, self.0.get().remembers())
    }
}

#[derive(Clone)]
pub struct StoryStore {
    logger: crate::diag::logger::DiagLogger,
    pub(crate) assistant: Arc<crate::story_assistant::StoryAssistantRegistry>,
    pub(crate) epub: Arc<crate::epub::EpubSessionRegistry>,
    pub(crate) blob_grant_epoch: Arc<AtomicU64>,
    pub(crate) pending_drafts_epoch: Arc<AtomicU64>,
    pub(crate) epub_settings_gate: Arc<RwLock<()>>,
    pub(crate) android_write_gate: AndroidWriteGate,
    pub(crate) task_path: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) gate: MaintenanceGate,
    pub(crate) sync_run_lock: Arc<Mutex<()>>,
    pub(crate) lore_cache: Arc<tavern::LoreCache>,
    pub(crate) last_lore: Arc<Mutex<std::collections::VecDeque<(String, String, crate::ipc::LoreReportV1)>>>,
    // This reader spans awaits between jobs. Each queued job retains
    // a second reader independently, even on caller cancellation.
    _op_guard: Option<Arc<tokio::sync::OwnedRwLockReadGuard<()>>>,
    pub coordinator: Arc<crate::generation::AttemptFinalizeCoordinator>,
    /// One operation at a time on a generation group. Taken before `coordinator`, never after.
    pub(crate) groups: Arc<crate::generation::AttemptFinalizeCoordinator>,
    pub auth: Arc<provider_core::VertexAuthCache>,
    pub db: StoryDbActor,
    pub hook: Arc<StoreMutationHook>,
    pub secrets: Arc<dyn SecretStore>,
    pub settings: Arc<crate::app_settings::AppSettingsService>,
    pub(crate) tasks: Arc<OnceLock<Weak<TaskManager>>>,
    pub(crate) device_link: Arc<OnceLock<Arc<crate::device_link::DeviceLinkManager>>>,
    /// The last `local_visibility_state.visibility_epoch` this process saw committed. Never goes back.
    pub(crate) visibility_epoch: Arc<std::sync::atomic::AtomicI64>,
    /// The epoch each running task was admitted under, for what its progress may show.
    pub(crate) task_epochs: Arc<std::sync::Mutex<std::collections::HashMap<String, i64>>>,
}
impl StoryStore {
    pub(crate) fn note_visibility_epoch(&self, epoch: i64) {
        self.visibility_epoch.fetch_max(epoch, std::sync::atomic::Ordering::SeqCst);
    }
    pub(crate) fn note_task_epoch(&self, task: &str, epoch: Option<i64>) {
        if let Some(epoch) = epoch {
            if let Ok(mut all) = self.task_epochs.lock() {
                all.insert(task.to_owned(), epoch);
            }
        }
    }
    /// Whether a task was admitted under an epoch that no longer holds.
    pub(crate) fn task_is_stale(&self, task: &str) -> bool {
        let now = self.current_visibility_epoch();
        self.task_epochs.lock().ok().and_then(|all| all.get(task).copied()).is_some_and(|e| e != now)
    }
    /// Words of the tasks, as the person as played now may see them.
    pub(crate) async fn task_access(&self, tasks: Vec<task_core::TaskRecord>) -> std::collections::HashMap<String, crate::ipc::convert::TaskAccess> {
        let read = self
            .db
            .execute_read(move |tx| {
                let mut all = std::collections::HashMap::new();
                for t in &tasks {
                    all.insert(t.id.clone(), crate::ipc::convert::task_access(tx, t)?);
                }
                Ok(all)
            })
            .await;
        read.unwrap_or_default()
    }
    pub(crate) fn current_visibility_epoch(&self) -> i64 {
        self.visibility_epoch.load(std::sync::atomic::Ordering::SeqCst)
    }
    /// Reads the epoch back after a change that may have raised it.
    pub(crate) async fn refresh_visibility_epoch(&self) -> i64 {
        if let Ok(epoch) = self.db.execute_control_read(s_epoch).await {
            self.note_visibility_epoch(epoch);
        }
        self.current_visibility_epoch()
    }
    pub(crate) fn task_manager(&self) -> Option<Arc<TaskManager>> {
        self.tasks.get().and_then(Weak::upgrade)
    }

    pub(crate) async fn operation(&self) -> Self {
        let mut store = self.clone();
        if store._op_guard.is_none() {
            store._op_guard = Some(Arc::new(self.gate.lock.clone().read_owned().await));
            let job_guard = Arc::new(self.gate.lock.clone().read_owned().await);
            store.db = self.db.with_guard(job_guard);
        }
        store
    }

    pub(crate) async fn purge(&self, scope: story_core::PurgeScope, fence: story_core::VisibilityFence) -> Result<story_core::TrashPurgeResult> {
        let dir = self.data_dir.clone();
        let protected = tokio::task::spawn_blocking(move || crate::music::protected_music_blobs(&dir))
            .await
            .map_err(|_| story_core::StoryCoreError::Unavailable)??;
        let (result, files) = story_core::purge_trash_with_protected(&self.db, self.hook.clone(), scope, fence, Arc::new(protected)).await?;
        if !files.is_empty() {
            let dir = self.data_dir.clone();
            let logger = self.logger.clone();
            // Serialize the final registration check and discard with the database writer.
            if self
                .db
                .execute_read(move |tx| {
                    let mut registered = tx.prepare("SELECT 1 FROM sync_blobs WHERE sha256=?")?;
                    for sha in files {
                        if !registered.exists([&sha])? && sync_core::blobs::discard(&dir, &sha).is_err() {
                            logger.warn("blobs", "A purged picture left its file behind");
                        }
                    }
                    Ok(())
                })
                .await
                .is_err()
            {
                self.logger.warn("blobs", "Could not finish purged picture cleanup");
            }
        }
        Ok(result)
    }

    pub(crate) fn sync_context(&self) -> sync_core::config::Context {
        sync_core::config::Context {
            db: self.db.clone(),
            data_dir: self.data_dir.clone(),
            secrets: self.secrets.clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn open_file(dir: &Path) -> Result<Self> {
        Self::open_with_settings(dir, Arc::new(crate::app_settings::AppSettingsService::open(dir)))
    }
    fn open_with_settings(dir: &Path, settings: Arc<crate::app_settings::AppSettingsService>) -> Result<Self> {
        let db = sync_core::open_db(dir)?;
        let gate = settings.android_write_gate.clone();
        db.install_write_gate(Arc::new(move |class| {
            if class == WriteClass::Standard && gate.is_active() {
                return Err(Domain("EPUB_WRITE_IN_PROGRESS"));
            }
            Ok(())
        }))?;
        let blob_grant_epoch = Arc::new(AtomicU64::new(0));
        let pending_drafts_epoch = Arc::new(AtomicU64::new(0));
        db.track_change_epochs(blob_grant_epoch.clone(), pending_drafts_epoch.clone())?;
        Ok(Self {
            logger: Default::default(),
            assistant: Default::default(),
            epub: Default::default(),
            blob_grant_epoch,
            pending_drafts_epoch,
            epub_settings_gate: settings.epub_settings_gate.clone(),
            android_write_gate: settings.android_write_gate.clone(),
            task_path: dir.join("tasks.db"),
            data_dir: dir.to_owned(),
            gate: MaintenanceGate::default(),
            sync_run_lock: Arc::default(),
            lore_cache: Arc::default(),
            last_lore: Arc::default(),
            _op_guard: None,
            auth: Arc::default(),
            coordinator: Arc::default(),
            groups: Arc::default(),
            db,
            hook: Arc::new(StoreMutationHook(settings.clone())),
            secrets: Arc::new(PlatformSecretStore::new(dir)),
            settings,
            tasks: Arc::default(),
            device_link: Arc::default(),
            visibility_epoch: Arc::new(std::sync::atomic::AtomicI64::new(1)),
            task_epochs: Arc::default(),
        })
    }
}
fn s_epoch(tx: &story_core::StoryTransaction<'_>) -> story_core::Result<i64> {
    if story_core::user_scripts_installed(tx)? {
        story_core::current_visibility_epoch(tx)
    } else {
        Ok(1)
    }
}
fn record_cleanup(ctrl: &LifecycleController, outcome: ShutdownDrainOutcome) {
    if matches!(outcome, ShutdownDrainOutcome::TimedOutOrDegraded) {
        ctrl.force_unclean_exit("STARTUP_CLEANUP_DEGRADED");
    }
}
#[cfg(test)]
pub async fn open_after_tasks(dir: &Path, mgr: &Arc<TaskManager>, ctrl: &LifecycleController) -> Result<StoryStore> {
    open_after_tasks_with_settings(dir, mgr, ctrl, Arc::new(crate::app_settings::AppSettingsService::open(dir))).await
}

pub async fn open_after_tasks_with_settings(
    dir: &Path,
    mgr: &Arc<TaskManager>,
    ctrl: &LifecycleController,
    settings: Arc<crate::app_settings::AppSettingsService>,
) -> Result<StoryStore> {
    let result = match StoryStore::open_with_settings(dir, settings) {
        Ok(mut store) => match crate::generation::initialize(mgr, &store).await {
            Ok(()) => {
                store.logger = ctrl.logger.clone();
                Ok(store)
            }
            Err(err) => {
                record_cleanup(ctrl, mgr.shutdown(SHUTDOWN_DEADLINE).await);
                if !store.db.drain_and_close(SHUTDOWN_DEADLINE).await {
                    ctrl.force_unclean_exit("STARTUP_CLEANUP_DEGRADED");
                }
                return Err(err);
            }
        },
        Err(err) => Err(err),
    };
    if result.is_err() {
        record_cleanup(ctrl, mgr.shutdown(SHUTDOWN_DEADLINE).await);
    }
    result
}

// If the outer lifecycle timer cancels the future (even before its first
// poll), close admission and signal the actor without extending the deadline.
struct CloseOnDrop(StoryDbActor);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.begin_close();
    }
}
pub fn composite_drain(mgr: Arc<TaskManager>, db: StoryDbActor) -> ResourceDrainFn {
    let guard = CloseOnDrop(db);
    Box::new(move |budget| {
        Box::pin(async move {
            let started = Instant::now();
            let tasks = mgr.shutdown(budget).await;
            let remaining = budget.saturating_sub(started.elapsed());
            let closed = guard.0.drain_and_close(remaining).await;
            if closed && matches!(tasks, ShutdownDrainOutcome::ClosedCleanly) && mgr.health_stats_sync().leaked_workers == 0 && started.elapsed() <= budget {
                ResourceDrainOutcome::ClosedCleanly
            } else {
                ResourceDrainOutcome::TimedOutOrDegraded
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diag::{
            instance_lock::{InstanceLock, InstanceLockError},
            logger::DiagLogger,
            session::{SessionRecord, SessionSentinel},
        },
        lifecycle::AppLifecycleState,
    };

    #[tokio::test]
    async fn story_open_failure_drains_tasks_and_preserves_failed_cleanup() {
        for degraded in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path();
            let lock = InstanceLock::acquire(path).unwrap();
            let session = SessionSentinel::start(path).unwrap();
            let ctrl = LifecycleController::new(DiagLogger::default());
            let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
            // Simulate a lost task actor before the startup cleanup tries to drain it.
            if degraded {
                assert!(matches!(mgr.shutdown(SHUTDOWN_DEADLINE).await, ShutdownDrainOutcome::ClosedCleanly));
            }
            std::fs::create_dir(path.join("story.db")).unwrap();
            let err = open_after_tasks(path, &mgr, &ctrl).await.err().unwrap();
            assert!(mgr.revision().await.is_err());
            ctrl.complete_startup_failed(err.code(), err.to_string(), Some(lock), Some(session));
            let prior = ctrl.try_begin_draining().unwrap();
            assert!(matches!(prior, AppLifecycleState::InitializationFailed { .. }));
            assert_eq!(ctrl.run_bounded_shutdown(prior, SHUTDOWN_DEADLINE).await, !degraded);
            drop(ctrl);
            let record: SessionRecord = serde_json::from_slice(&std::fs::read(SessionSentinel::path_for(path)).unwrap()).unwrap();
            assert_eq!(record.clean_exit, !degraded);
            if degraded {
                assert_eq!(record.exit_reason.as_deref(), Some("DegradedExit"));
                assert!(matches!(InstanceLock::acquire(path), Err(InstanceLockError::AlreadyRunning { .. })));
            } else {
                assert!(InstanceLock::acquire(path).is_ok());
            }
        }
    }
    #[tokio::test]
    async fn composite_closes_tasks_before_story_and_honors_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
        let store = StoryStore::open_file(path).unwrap();
        let db = store.db;
        assert_eq!(
            db.execute_read(|tx| Ok(tx.query_row("SELECT schema_version FROM story_meta", [], |r| r.get::<_, i64>(0))?))
                .await
                .unwrap(),
            23
        );
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let actor = db.clone();
        let job = tokio::spawn(async move {
            actor
                .execute_read(move |_| {
                    let _ = entered.send(());
                    blocked.recv_timeout(SHUTDOWN_DEADLINE).unwrap();
                    Ok(())
                })
                .await
        });
        waiting.await.unwrap();
        let drain = tokio::spawn(composite_drain(mgr.clone(), db.clone())(SHUTDOWN_DEADLINE));
        tokio::time::timeout(SHUTDOWN_DEADLINE, async {
            // revision() marks the manager degraded on disconnect. Observe without changing its state.
            while mgr.verify_invariants().await.is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!drain.is_finished());
        release.send(()).unwrap();
        job.await.unwrap().unwrap();
        assert_eq!(drain.await.unwrap(), ResourceDrainOutcome::ClosedCleanly);
        assert!(db.execute_read(|_| Ok(())).await.is_err());
        let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
        let db = StoryStore::open_file(path).unwrap().db;
        assert_eq!(
            composite_drain(mgr, db.clone())(std::time::Duration::ZERO).await,
            ResourceDrainOutcome::TimedOutOrDegraded
        );
        assert!(db.execute_read(|_| Ok(())).await.is_err());
    }
}

#[tokio::test]
async fn standalone_and_combined_migration_backups() {
    for (from, to) in [
        (3, 4),
        (4, 5),
        (3, 5),
        (5, 6),
        (3, 6),
        (6, 7),
        (3, 7),
        (1, 8),
        (2, 8),
        (3, 8),
        (4, 8),
        (5, 8),
        (6, 8),
        (7, 8),
        (8, 9),
        (16, 17),
        (17, 18),
        (18, 19),
        (18, 20),
        (19, 20),
        (19, 21),
        (20, 21),
        (20, 22),
        (21, 22),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let open = |n| StoryDbActor::open_file(dir.path().join("story.db"), sync_core::migrations().into_iter().take(n).collect()).unwrap();
        let old = open(from);
        old.execute_write(move |tx| {
            tx.execute_batch(
                "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('a','persona','A',0,0);
            INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','Book','a',0,0,0);
            INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('s',1,'uid',0,0,'scene','user','preserved');
            INSERT INTO event_audience VALUES('s',1,'a');
            INSERT INTO threads(id,story_id,channel,created_at) VALUES('t','s','scene',0);
            INSERT INTO thread_events(story_id,seq,thread_id,op) VALUES('s',1,'t','create');",
            )?;
            if from >= 8 {
                tx.execute("INSERT INTO story_cast VALUES('s','a',0)", [])?;
            }
            if to == 9 {
                tx.execute_batch(
                    "INSERT INTO library_items VALUES('book','lorebook','Harbor','global',NULL,1,0,'book','{}','{}',1,2,NULL);
                     INSERT INTO story_lorebooks VALUES('s','book',0);",
                )?;
            }
            if to == 8 {
                assert!(!story_core::sync_v8_installed(tx)?);
                tx.execute_batch(
                    "INSERT INTO story(id,title,parent_id,fork_seq,fork_revision,clock_at,created_at,updated_at)
                     VALUES('child','Historical','s',1,0,0,0,0);
                     INSERT INTO event(story_id,seq,uid,origin_uid,at_ms,real_at_ms,channel,kind,body)
                     VALUES('child',1,'legacy-copy','uid',0,0,'scene','user','historical');",
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
        assert!(old.drain_and_close(SHUTDOWN_DEADLINE).await);
        let db = open(to);
        db.execute_read(move |tx| {
            assert_eq!(tx.query_row("SELECT schema_version FROM story_meta", [], |r| r.get::<_, i64>(0))?, to as i64);
            assert_eq!(tx.query_row("SELECT count(*) FROM generation_receipts", [], |r| r.get::<_, i64>(0))?, 0);
            assert!(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?);
            Ok(())
        })
        .await
        .unwrap();
        if to == 8 {
            db.execute_read(|tx| {
                let (gen, device): (i64, String) = tx.query_row(
                    "SELECT restore_generation,device_id FROM story_meta JOIN sync_device_config USING(id) WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                assert_eq!(gen, 1);
                assert_eq!(uuid::Uuid::parse_str(&device).unwrap().get_version_num(), 4);
                assert_eq!(story_core::winner(tx, "child", 1)?.uid, story_core::det_shadow_uid("child", 1, "uid"));
                assert_eq!(story_core::current_event_hash(tx, "s", 1)?.len(), 64);
                assert!(tx
                    .prepare("SELECT 1 FROM sync_entity_provenance WHERE entity_kind='legacy_thread' AND updated_at=0")?
                    .exists([])?);
                Ok(())
            })
            .await
            .unwrap();
        }
        if to == 9 {
            db.execute_write(|tx| {
                let book = story_core::library_list(tx, None, false)?.remove(0);
                assert_eq!((book.name.as_str(), book.updated_at), ("Harbor", 2));
                assert_eq!(story_core::library_binding(tx, "s")?.lorebook_ids, ["book"]);
                tx.execute("UPDATE library_items SET kind='font'", [])?;
                assert!(tx.execute("UPDATE library_items SET kind='unknown'", []).is_err());
                assert!(tx.execute("DELETE FROM library_items", []).is_err());
                Ok(())
            })
            .await
            .unwrap();
        }
        if to >= 7 {
            db.execute_write(|tx| {
                assert_eq!(tx.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, u32>(0))?, 1);
                assert_eq!(tx.query_row("PRAGMA legacy_alter_table", [], |r| r.get::<_, u32>(0))?, 0);
                assert!(tx.prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'preserved'")?.exists([])?);
                story_core::require_cast(tx, "s", "a")?;
                for (i, c) in ["board:town", "letter:p_123456789012345678901234", "notice:guild"].into_iter().enumerate() {
                    let n = i as i64 + 2;
                    tx.execute(
                        "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('s',?1,?2,0,0,?2,'assistant','inserted')",
                        (n, c),
                    )?;
                    tx.execute("INSERT INTO threads(id,story_id,channel,created_at) VALUES(?1,'s',?1,0)", [c])?;
                    tx.execute(
                        "INSERT INTO held_drafts(id,attempt_id,story_id,channel,audience_ids_json,content,conflict_reason,snapshot_seq,current_seq,created_at)
                        VALUES(?1,?1,'s',?1,'[]','','test',0,0,0)",
                        [c],
                    )?;
                    assert!(tx.prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'inserted'")?.exists([])?);
                    tx.execute("UPDATE event SET body='modified' WHERE seq=?", [n])?;
                    assert!(tx.prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'modified'")?.exists([])?);
                    tx.execute("DELETE FROM event WHERE seq=?", [n])?;
                    assert!(!tx
                        .prepare("SELECT 1 FROM event_body_fts WHERE event_body_fts MATCH 'modified OR inserted'")?
                        .exists([])?);
                }
                assert!(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?);
                Ok(())
            })
            .await
            .unwrap();
        }
        assert!(std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(&format!("story-pre-v{to}-"))));
        assert!(db.drain_and_close(SHUTDOWN_DEADLINE).await);
    }
}

#[tokio::test]
async fn cancelled_publisher_and_rolled_back_reservation_own_their_guards() {
    use crate::app_settings::AppSettingsError;
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let gate = store.publish_guard().await.unwrap();
    let (started, entered) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let actor = store.db.clone();
    let job = tokio::spawn(async move {
        actor
            .execute_control_write_with_post_commit_result(
                move |_| {
                    started.send(()).unwrap();
                    wait.recv_timeout(SHUTDOWN_DEADLINE).unwrap();
                    Ok(())
                },
                move |_| drop(gate),
            )
            .await
    });
    entered.await.unwrap();
    job.abort();
    assert!(job.await.is_err());
    assert!(matches!(store.settings.update(Default::default()), Err(AppSettingsError::EpubWriteInProgress)));
    let yt = crate::yt_bridge::YtBridgeServer::default();
    assert_eq!(yt.update(&store.settings, Default::default()).await.unwrap_err(), "EPUB_WRITE_IN_PROGRESS");
    assert_eq!(store.settings.reasoning_settings_epoch.load(Ordering::SeqCst), 0);
    release.send(()).unwrap();
    store.db.execute_control_read(|_| Ok(())).await.unwrap();
    store.settings.update(Default::default()).unwrap();
    assert_eq!(store.settings.reasoning_settings_epoch.load(Ordering::SeqCst), 1);
    let slot = store.begin_export().await.unwrap();
    assert!(store.reserve_android(slot, |_| Err(story_core::INVALID)).await.is_err());
    assert!(!store.android_write_gate.has_active_export());
    assert!(!store.android_write_gate.is_active());
    store.settings.update(Default::default()).unwrap();
}

#[tokio::test]
async fn android_watcher_keeps_gate_and_epochs_publish_only_after_commit() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    let epoch = || store.blob_grant_epoch.load(Ordering::SeqCst);
    let grant = |tx: &story_core::StoryTransaction<'_>| story_core::grant_blob(tx, &"a".repeat(64), "global", None, None, &[]);
    assert!(store
        .db
        .execute_write(move |tx| {
            grant(tx)?;
            Err::<(), _>(story_core::INVALID)
        })
        .await
        .is_err());
    assert_eq!(epoch(), 0);
    store.db.execute_write(grant).await.unwrap();
    assert_eq!(epoch(), 1);
    let slot = store.begin_export().await.unwrap();
    let lease = store.reserve_android(slot, |_| Ok(())).await.unwrap();
    let (done, wait) = std::sync::mpsc::channel();
    let watcher = std::thread::spawn(move || {
        wait.recv_timeout(SHUTDOWN_DEADLINE).unwrap();
        drop(lease);
    });
    assert!(store.settings.update(Default::default()).is_err());
    assert!(store.begin_export().await.is_err());
    assert_eq!(store.db.execute_write(|_| Ok(())).await.unwrap_err().code(), "EPUB_WRITE_IN_PROGRESS");
    store
        .db
        .execute_control_write_with_class(WriteClass::BillingSettlement, |_| Ok(()))
        .await
        .unwrap();
    done.send(()).unwrap();
    watcher.join().unwrap();
    store.db.execute_write(|tx| Ok(tx.execute("DELETE FROM blob_visibility", [])?)).await.unwrap();
    assert_eq!(epoch(), 2);
    assert_eq!(store.pending_drafts_epoch.load(Ordering::SeqCst), 0);
}
