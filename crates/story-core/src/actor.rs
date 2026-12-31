use crate::{new_id, now_ms, Result, StoryCoreError as Error};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, TrySendError},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use tokio::sync::{oneshot, RwLock};

pub struct SchemaMigration {
    pub needs_fk_rebuild: bool,
    pub id: u32,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const STORY_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 1,
    name: "0001_story_v1",
    sql: crate::SCHEMA_V1_SQL,
};

fn backup(conn: &Connection, path: &Path, target: u32) -> Result<()> {
    let dir = path
        .canonicalize()?
        .parent()
        .ok_or(Error::Configuration)?
        .join("backups");
    fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let mut stamp = now_ms();
    let dest = loop {
        let file = dir.join(format!("story-pre-v{target}-{stamp}.db"));
        if !file.try_exists()? {
            break file;
        }
        stamp += 1;
    };
    conn.execute(
        "VACUUM INTO ?1",
        [dest.to_str().ok_or(Error::Configuration)?],
    )?;
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        let name = e.file_name();
        let Some((version, time)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("story-pre-v"))
            .and_then(|s| s.strip_suffix(".db"))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        if let (Ok(_), Ok(ms)) = (version.parse::<u32>(), time.parse::<i64>()) {
            if e.file_type()?.is_file() {
                files.push((ms, e.path()));
            }
        }
    }
    files.sort_unstable();
    for (_, file) in files.into_iter().rev().skip(5) {
        fs::remove_file(file)?;
    }
    Ok(())
}

struct RebuildGuard<'a>(&'a Connection);

impl Drop for RebuildGuard<'_> {
    fn drop(&mut self) {
        let _ = self
            .0
            .execute_batch("PRAGMA foreign_keys=ON; PRAGMA legacy_alter_table=OFF;");
    }
}

fn initialize(path: &Path, migrations: Vec<SchemaMigration>) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=500;",
    )?;
    let mode: String = db.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
    if mode != "wal" {
        return Err(Error::Configuration);
    }
    for (pragma, value) in [
        ("synchronous", 2),
        ("foreign_keys", 1),
        ("busy_timeout", 500),
    ] {
        if db.pragma_query_value(None, pragma, |r| r.get::<_, i64>(0))? != value {
            return Err(Error::Configuration);
        }
    }
    let supported = migrations.last().ok_or(Error::Configuration)?.id;
    if migrations
        .iter()
        .enumerate()
        .any(|(i, m)| m.id as usize != i + 1)
    {
        return Err(Error::Configuration);
    }
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='story_meta')",
        [],
        |r| r.get(0),
    )?;
    let found: i64 = if exists {
        db.query_row(
            "SELECT schema_version FROM story_meta WHERE id=1",
            [],
            |r| r.get(0),
        )?
    } else {
        0
    };
    if found > i64::from(supported) {
        return Err(Error::SchemaTooNew { found, supported });
    }
    if found > 0 && found < i64::from(supported) {
        backup(&db, path, supported)?;
    }
    for migration in migrations.into_iter().filter(|m| i64::from(m.id) > found) {
        migrate(&db, migration)?;
    }
    // v19 stores clock-only checkpoints as events. Older v19 installations
    // have the same tables but indexed all events, including empty checkpoints.
    if supported >= 19 && !db.prepare("SELECT 1 FROM sqlite_master WHERE name='event_fts_insert' AND instr(sql, 'new.kind') > 0")?.exists([])? {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch("
            DROP TRIGGER event_fts_insert;
            DROP TRIGGER event_fts_update;
            CREATE TRIGGER event_fts_insert AFTER INSERT ON event
            WHEN new.deleted=0 AND new.purged=0 AND new.kind <> 'clock' BEGIN
                INSERT INTO event_fts_map(story_id,seq) VALUES(new.story_id,new.seq);
                INSERT INTO event_body_fts(rowid,body) VALUES(last_insert_rowid(),new.body);
            END;
            CREATE TRIGGER event_fts_update AFTER UPDATE OF body,deleted,purged,kind ON event BEGIN
                DELETE FROM event_body_fts WHERE rowid=(SELECT id FROM event_fts_map WHERE story_id=old.story_id AND seq=old.seq);
                DELETE FROM event_fts_map WHERE story_id=old.story_id AND seq=old.seq;
                INSERT INTO event_fts_map(story_id,seq) SELECT new.story_id,new.seq WHERE new.deleted=0 AND new.purged=0 AND new.kind <> 'clock';
                INSERT INTO event_body_fts(rowid,body) SELECT id,new.body FROM event_fts_map WHERE story_id=new.story_id AND seq=new.seq;
            END;
            DELETE FROM event_body_fts WHERE rowid IN (SELECT m.id FROM event_fts_map m JOIN event e USING(story_id,seq) WHERE e.kind='clock');
            DELETE FROM event_fts_map WHERE (story_id,seq) IN (SELECT story_id,seq FROM event WHERE kind='clock');
        ")?;
        tx.commit()?;
    }
    if supported >= 8 {
        crate::sync::install_provenance(&db)?;
    }
    Ok(db)
}

fn migrate(db: &Connection, migration: SchemaMigration) -> Result<()> {
    let _restore = migration.needs_fk_rebuild.then_some(db).map(RebuildGuard);
    if migration.needs_fk_rebuild {
        db.execute_batch("PRAGMA foreign_keys=OFF; PRAGMA legacy_alter_table=ON;")?;
    }
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
    tx.execute_batch(migration.sql)?;
    if migration.id == 1 {
        tx.execute(
            "INSERT INTO story_meta(id,database_id,schema_version) VALUES(1,?1,1)",
            [new_id()],
        )?;
    }
    if migration.id == 8 {
        crate::sync::initialize(&tx)?;
    }
    if migration.id == crate::USER_SCRIPTS_MIGRATION.id {
        crate::upgrade_pre_v19(&tx)?;
    }
    tx.execute(
        "UPDATE story_meta SET schema_version=?1 WHERE id=1",
        [migration.id],
    )?;
    if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(Error::MigrationIntegrityFailed);
    }
    tx.commit()?;
    Ok(())
}

type Job = Box<dyn FnOnce(&mut Connection) + Send>;
enum Control {
    Run(Job),
    DrainAndClose(oneshot::Sender<bool>),
}
/// A committed change, in actor order. No story content leaves the transaction.
#[derive(Clone, Copy)]
pub struct StoryCommit {
    pub visibility_epoch: i64,
    pub restore_generation: i64,
    pub visibility_changed: bool,
    pub restore_changed: bool,
}
type Observer = Arc<dyn Fn(StoryCommit) + Send + Sync>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WriteClass {
    #[default]
    Standard,
    /// Local payment bookkeeping only, never attaching results to a story.
    BillingSettlement,
}

pub type WriteGate = Arc<dyn Fn(WriteClass) -> Result<()> + Send + Sync>;
fn stamp(db: &Connection) -> Option<(i64, i64)> {
    db.query_row(
        "SELECT visibility_epoch,restore_generation FROM local_visibility_state,story_meta
         WHERE local_visibility_state.id=1 AND story_meta.id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .ok()
}
/// Connection-local counters follow SQLite savepoints, cascades and rollback.
/// They cover sync/restore and nested mutations without duplicating hooks at call sites.
struct ChangeEpochs {
    grants: Arc<std::sync::atomic::AtomicU64>,
    drafts: Arc<std::sync::atomic::AtomicU64>,
    installed: OnceLock<()>,
}

impl ChangeEpochs {
    fn prepare(&self, db: &mut Connection) -> Result<()> {
        if self.installed.get().is_some() {
            return Ok(());
        }
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TEMP TABLE change_epochs(grants INTEGER, drafts INTEGER);
                          INSERT INTO change_epochs VALUES(0,0);",
        )?;
        for (table, field) in [
            ("blob_visibility", "grants"),
            ("held_drafts", "drafts"),
            ("generation_receipts", "drafts"),
        ] {
            for op in ["INSERT", "UPDATE", "DELETE"] {
                let when = match (table, op) {
                    ("generation_receipts", "INSERT") => "WHEN NEW.outcome_kind='draft'",
                    ("generation_receipts", "DELETE") => "WHEN OLD.outcome_kind='draft'",
                    ("generation_receipts", _) => {
                        "WHEN OLD.outcome_kind='draft' OR NEW.outcome_kind='draft'"
                    }
                    _ => "",
                };
                tx.execute_batch(&format!(
                    "CREATE TEMP TRIGGER track_{table}_{op} AFTER {op} ON main.{table} {when}
                    BEGIN UPDATE change_epochs SET {field}={field}+1; END;"
                ))?;
            }
        }
        tx.commit()?;
        let _ = self.installed.set(());
        Ok(())
    }
    fn publish(&self, (grants, drafts): (i64, i64)) {
        use std::sync::atomic::Ordering;
        self.grants.fetch_max(grants as u64, Ordering::SeqCst);
        self.drafts.fetch_max(drafts as u64, Ordering::SeqCst);
    }
}

/// Distinguishes writes that mutate story/config/memory state from pure budget-ledger writes.
/// Independent of Android `WriteClass` so mixed `BillingSettlement` writes (which also append/mutate
/// events) still trigger Story Assistant mutation tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationScope {
    MutatesStoryOrConfig,
    PureBillingOnly,
}

struct MutationGuard<'a> {
    seq: Arc<AtomicU64>,
    _pause: tokio::sync::RwLockWriteGuard<'a, ()>,
}
impl<'a> MutationGuard<'a> {
    fn acquire(seq: Arc<AtomicU64>, pause: &'a RwLock<()>) -> Self {
        let guard = pause.blocking_write();
        seq.fetch_add(1, Ordering::SeqCst);
        Self { seq, _pause: guard }
    }
}
impl Drop for MutationGuard<'_> {
    fn drop(&mut self) {
        self.seq.fetch_add(1, Ordering::SeqCst);
    }
}

struct Actor {
    epochs: OnceLock<Arc<ChangeEpochs>>,
    observer: OnceLock<Observer>,
    write_gate: Arc<OnceLock<WriteGate>>,
    mutation_seq: Arc<AtomicU64>,
    mutation_pause: Arc<RwLock<()>>,
    // Serializes admission with closing the queue. SQLite never runs under this lock.
    jobs: Mutex<Option<mpsc::SyncSender<Job>>>,
    control: mpsc::Sender<Control>,
    thread: thread::Thread,
}

impl Drop for Actor {
    fn drop(&mut self) {
        self.jobs
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.thread.unpark();
    }
}

#[derive(Clone)]
pub struct StoryDbActor(Arc<Actor>, Option<Arc<dyn Send + Sync>>);
impl StoryDbActor {
    /// Install before admitting writes, on a database with migration 0019 or later.
    pub fn track_change_epochs(
        &self,
        grants: Arc<std::sync::atomic::AtomicU64>,
        drafts: Arc<std::sync::atomic::AtomicU64>,
    ) -> Result<()> {
        self.0
            .epochs
            .set(Arc::new(ChangeEpochs {
                grants,
                drafts,
                installed: OnceLock::new(),
            }))
            .map_err(|_| Error::Configuration)
    }

    /// Shared by every handle. Accepted jobs consult the gate on the DB thread.
    pub fn install_write_gate(&self, gate: WriteGate) -> Result<()> {
        self.0
            .write_gate
            .set(gate)
            .map_err(|_| Error::Configuration)
    }

    /// Install once on the shared actor, including guarded and control writes.
    pub fn observe_commits(&self, observer: impl Fn(StoryCommit) + Send + Sync + 'static) {
        let _ = self.0.observer.set(Arc::new(observer));
    }
    pub fn open_file(path: PathBuf, migrations: Vec<SchemaMigration>) -> Result<Self> {
        Self::with_capacity(path, migrations, 128)
    }
    pub fn with_capacity(
        path: PathBuf,
        migrations: Vec<SchemaMigration>,
        capacity: usize,
    ) -> Result<Self> {
        let (ready, opened) = mpsc::channel();
        let (jobs, rx) = mpsc::sync_channel::<Job>(capacity);
        let (control, stop) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("story-db".into())
            .spawn(move || {
                let mut db = match initialize(&path, migrations) {
                    Ok(db) => db,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                loop {
                    // Admission and the close barrier are serialized by jobs.
                    // No accepted control write can follow DrainAndClose.
                    match stop.try_recv() {
                        Ok(Control::Run(run)) => {
                            run(&mut db);
                            continue;
                        }
                        Ok(Control::DrainAndClose(done)) => {
                            for run in rx.try_iter() {
                                run(&mut db);
                            }
                            let _ = done.send(db.close().is_ok());
                            return;
                        }
                        Err(_) => {}
                    }
                    match rx.try_recv() {
                        Ok(run) => run(&mut db),
                        Err(mpsc::TryRecvError::Empty) => thread::park(),
                        Err(mpsc::TryRecvError::Disconnected) => {
                            // Sender dropped between the two polls. Finish any
                            // accepted controls (including a racing close).
                            for cmd in stop.try_iter() {
                                match cmd {
                                    Control::Run(run) => run(&mut db),
                                    Control::DrainAndClose(done) => {
                                        let _ = done.send(db.close().is_ok());
                                        return;
                                    }
                                }
                            }
                            return;
                        }
                    }
                }
            })?;
        opened.recv().map_err(|_| Error::ActorLost)??;
        Ok(Self(
            Arc::new(Actor {
                epochs: Default::default(),
                observer: Default::default(),
                write_gate: Default::default(),
                mutation_seq: Arc::new(AtomicU64::new(0)),
                mutation_pause: Arc::new(RwLock::new(())),
                jobs: Mutex::new(Some(jobs)),
                control,
                thread: handle.thread().clone(),
            }),
            None,
        ))
    }
    pub fn mutation_seq(&self) -> u64 {
        self.0.mutation_seq.load(Ordering::SeqCst)
    }
    pub fn mutation_pause(&self) -> Arc<RwLock<()>> {
        self.0.mutation_pause.clone()
    }
    async fn execute<R: Send + 'static>(
        &self,
        priority: bool,
        class: Option<WriteClass>,
        scope: MutationScope,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.transaction(priority, class, scope, f, |_| {})
            .await
            .map(|(out, ())| out)
    }
    pub fn with_guard(&self, guard: Arc<dyn Send + Sync>) -> Self {
        Self(self.0.clone(), Some(guard))
    }
    pub async fn execute_control_write_with_post_commit<R: Send + 'static>(
        &self,
        tx_fn: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
        post_commit_fn: impl FnOnce(&R) + Send + 'static,
    ) -> Result<R> {
        self.execute_control_write_with_post_commit_result(tx_fn, post_commit_fn)
            .await
            .map(|(out, ())| out)
    }
    /// The actor owns both closures through commit, even if the caller cancels.
    /// A failure returned as P cannot roll back the committed transaction.
    pub async fn execute_control_write_with_post_commit_result<R, P, F, A>(
        &self,
        tx_fn: F,
        post_commit_fn: A,
    ) -> Result<(R, P)>
    where
        R: Send + 'static,
        P: Send + 'static,
        F: FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
        A: FnOnce(&R) -> P + Send + 'static,
    {
        self.transaction(
            true,
            Some(WriteClass::Standard),
            MutationScope::MutatesStoryOrConfig,
            tx_fn,
            post_commit_fn,
        )
        .await
    }

    async fn transaction<R: Send + 'static, P: Send + 'static>(
        &self,
        priority: bool,
        class: Option<WriteClass>,
        scope: MutationScope,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
        after: impl FnOnce(&R) -> P + Send + 'static,
    ) -> Result<(R, P)> {
        let epochs = class.and_then(|_| self.0.epochs.get().cloned());
        let observer = self.0.observer.get().cloned();
        let gate = self.0.write_gate.clone();
        let mutation_seq = self.0.mutation_seq.clone();
        let mutation_pause = self.0.mutation_pause.clone();
        self.submit(priority, move |db| {
            let _mutation_guard = (class.is_some()
                && scope == MutationScope::MutatesStoryOrConfig)
                .then(|| MutationGuard::acquire(mutation_seq, &mutation_pause));
            let behavior = if let Some(class) = class {
                if let Some(check) = gate.get() {
                    check(class)?;
                }
                TransactionBehavior::Immediate
            } else {
                TransactionBehavior::Deferred
            };
            if let Some(e) = &epochs {
                e.prepare(db)?;
            }
            let changes = db.total_changes();
            let before = if observer.is_some() && class.is_some() {
                stamp(db)
            } else {
                None
            };
            // Deferred transactions alone still permit writes. Prevent reads
            // bypassing an installed gate and restore the connection on error.
            let readonly = class.is_none() && gate.get().is_some();
            if readonly {
                db.pragma_update(None, "query_only", true)?;
            }
            let result = (|| -> Result<R> {
                let tx = db.transaction_with_behavior(behavior)?;
                let out = f(&tx)?;
                let counters = if let Some(e) = epochs {
                    let values = tx
                        .prepare_cached("SELECT grants,drafts FROM temp.change_epochs")?
                        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                    Some((e, values))
                } else {
                    None
                };
                tx.commit()?;
                if let Some((e, values)) = counters {
                    e.publish(values);
                }
                Ok(out)
            })();
            if readonly {
                db.pragma_update(None, "query_only", false)?;
            }
            let out = result?;
            let post = after(&out);
            if db.total_changes() != changes {
                if let (
                    Some(observer),
                    Some((epoch, generation)),
                    Some((visibility_epoch, restore_generation)),
                ) = (observer, before, stamp(db))
                {
                    observer(StoryCommit {
                        visibility_epoch,
                        restore_generation,
                        visibility_changed: epoch != visibility_epoch,
                        restore_changed: generation != restore_generation,
                    });
                }
            }
            Ok((out, post))
        })
        .await
    }
    pub async fn vacuum_into(&self, dest: PathBuf) -> Result<()> {
        let gate = self.0.write_gate.clone();
        self.submit(true, move |db| {
            if let Some(check) = gate.get() {
                check(WriteClass::Standard)?;
            }
            let parent = dest.parent().ok_or(Error::Configuration)?;
            if !db.is_autocommit() || dest.try_exists()? {
                return Err(Error::Configuration);
            }
            fs::create_dir_all(parent)?;
            db.execute(
                "VACUUM INTO ?1",
                [dest.to_str().ok_or(Error::Configuration)?],
            )?;
            let mut backups = Vec::new();
            for file in fs::read_dir(parent)? {
                let file = file?;
                if file.file_type()?.is_file()
                    && file
                        .file_name()
                        .to_str()
                        .is_some_and(|n| n.starts_with("story-pre-restore-") && n.ends_with(".db"))
                {
                    backups.push((file.metadata()?.modified()?, file.path()));
                }
            }
            backups.sort_unstable();
            for (_, path) in backups.into_iter().rev().skip(5) {
                fs::remove_file(path)?;
            }
            Ok(())
        })
        .await
    }
    async fn submit<R: Send + 'static>(
        &self,
        priority: bool,
        run: impl FnOnce(&mut Connection) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        let (send, recv) = oneshot::channel();
        let guard = self.1.clone();
        let job = Box::new(move |db: &mut Connection| {
            let result = run(db);
            drop(guard);
            let _ = send.send(result);
        });
        {
            let admission = self.0.jobs.lock().map_err(|_| Error::ActorLost)?;
            let normal = admission.as_ref().ok_or(Error::Unavailable)?;
            if priority {
                self.0
                    .control
                    .send(Control::Run(job))
                    .map_err(|_| Error::ActorLost)?;
            } else {
                normal.try_send(job).map_err(|e| match e {
                    TrySendError::Full(_) => Error::QueueFull,
                    TrySendError::Disconnected(_) => Error::ActorLost,
                })?;
            }
        }
        self.0.thread.unpark();
        recv.await.map_err(|_| Error::ActorLost)?
    }
    pub async fn execute_read<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(false, None, MutationScope::PureBillingOnly, f)
            .await
    }
    pub async fn execute_write<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute_write_with_class(WriteClass::Standard, f).await
    }
    pub async fn execute_write_with_class<R: Send + 'static>(
        &self,
        class: WriteClass,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(false, Some(class), MutationScope::MutatesStoryOrConfig, f)
            .await
    }
    pub async fn execute_control_read<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(true, None, MutationScope::PureBillingOnly, f)
            .await
    }
    pub async fn execute_control_write<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute_control_write_with_class(WriteClass::Standard, f)
            .await
    }
    pub async fn execute_control_write_with_class<R: Send + 'static>(
        &self,
        class: WriteClass,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(true, Some(class), MutationScope::MutatesStoryOrConfig, f)
            .await
    }
    /// Pure budget reservation on the control queue (`priority = true, WriteClass::Standard`).
    /// Keeps FIFO ordering with control-queue reconciliation under normal-queue saturation.
    pub async fn execute_pure_billing_reserve<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(
            true,
            Some(WriteClass::Standard),
            MutationScope::PureBillingOnly,
            f,
        )
        .await
    }
    /// Pure budget settlement / reconciliation on the control queue (`priority = true, WriteClass::BillingSettlement`).
    pub async fn execute_pure_billing_settle<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        self.execute(
            true,
            Some(WriteClass::BillingSettlement),
            MutationScope::PureBillingOnly,
            f,
        )
        .await
    }
    pub fn begin_close(&self) -> Option<oneshot::Receiver<bool>> {
        let mut jobs = self.0.jobs.lock().ok()?;
        let sender = jobs.take()?;
        let (send, recv) = oneshot::channel();
        self.0.control.send(Control::DrainAndClose(send)).ok()?;
        drop(sender);
        self.0.thread.unpark();
        Some(recv)
    }
    pub async fn drain_and_close(&self, budget: Duration) -> bool {
        let Some(recv) = self.begin_close() else {
            return false;
        };
        !budget.is_zero() && matches!(tokio::time::timeout(budget, recv).await, Ok(Ok(true)))
    }
}

#[test]
fn failed_rebuild_rolls_back_before_restoring_both_pragmas() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    migrate(&db, STORY_MIGRATION).unwrap();
    let broken=SchemaMigration{
        id:7,name:"broken",needs_fk_rebuild:true,
        sql:"INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('bad','bad','missing',0,0,0);",
    };
    assert!(matches!(
        migrate(&db, broken),
        Err(Error::MigrationIntegrityFailed)
    ));
    assert_eq!(
        db.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("PRAGMA legacy_alter_table", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(!db
        .prepare("SELECT 1 FROM story")
        .unwrap()
        .exists([])
        .unwrap());
    assert_eq!(
        db.query_row("SELECT schema_version FROM story_meta", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
