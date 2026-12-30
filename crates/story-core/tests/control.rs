use story_core::*;

#[tokio::test]
async fn gate_covers_guarded_normal_control_and_post_commit_writes() -> Result<()> {
    use std::sync::Arc;
    let dir = tempfile::tempdir()?;
    let db = StoryDbActor::open_file(dir.path().join("db"), vec![STORY_MIGRATION])?;
    let copy = db.with_guard(Arc::new(()));
    db.install_write_gate(Arc::new(|class| {
        assert_eq!(std::thread::current().name(), Some("story-db"));
        match class {
            WriteClass::Standard => Err(StoryCoreError::Domain("EPUB_WRITE_IN_PROGRESS")),
            WriteClass::BillingSettlement => Ok(()),
        }
    }))?;
    let denied = |r: Result<i64>| assert_eq!(r.unwrap_err().code(), "EPUB_WRITE_IN_PROGRESS");
    denied(copy.execute_write(bump_revision).await);
    denied(db.execute_control_write(bump_revision).await);
    denied(
        db.execute_control_write_with_post_commit(bump_revision, |_| panic!())
            .await,
    );
    denied(
        db.execute_control_write_with_post_commit_result(bump_revision, |_| ())
            .await
            .map(|r| r.0),
    );
    assert!(db.execute_read(bump_revision).await.is_err());
    assert!(db.execute_control_read(bump_revision).await.is_err());
    assert_eq!(
        copy.execute_write_with_class(WriteClass::BillingSettlement, bump_revision)
            .await?,
        1
    );
    assert_eq!(
        copy.execute_control_write_with_class(WriteClass::BillingSettlement, bump_revision)
            .await?,
        2
    );
    db.execute_read(|_| Ok(())).await
}

#[tokio::test]
async fn post_commit_owns_guard_until_published_even_on_caller_cancel() -> Result<()> {
    use std::sync::Arc;
    use tokio::sync::RwLock;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db");
    let db = StoryDbActor::open_file(path.clone(), vec![STORY_MIGRATION])?;
    let lock = Arc::new(RwLock::new(()));
    let guard = lock.clone().read_owned().await;
    let check = lock.clone();
    let result = db
        .execute_control_write_with_post_commit_result(
            move |tx| {
                assert!(check.try_write().is_err());
                bump_revision(tx)
            },
            move |out| {
                let _held = guard;
                let other = rusqlite::Connection::open(path).unwrap();
                let revision: i64 = other
                    .query_row("SELECT revision FROM story_meta", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(*out, revision);
                "published"
            },
        )
        .await?;
    assert_eq!(result, (1, "published"));
    assert!(lock.try_write().is_ok());

    let (start, started) = tokio::sync::oneshot::channel();
    let (resume, wait) = std::sync::mpsc::channel();
    let (done, finished) = tokio::sync::oneshot::channel();
    let guard = lock.clone().read_owned().await;
    let check = lock.clone();
    let copy = db.clone();
    let task = tokio::spawn(async move {
        copy.execute_control_write_with_post_commit_result(
            move |tx| {
                start.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
                bump_revision(tx)
            },
            move |out| {
                assert!(check.try_write().is_err());
                done.send(*out).unwrap();
                drop(guard);
            },
        )
        .await
    });
    started.await.unwrap();
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(lock.try_write().is_err());
    resume.send(()).unwrap();
    assert_eq!(finished.await.unwrap(), 2);
    db.execute_read(|_| Ok(())).await?;
    assert!(lock.try_write().is_ok());

    let guard = lock.clone().read_owned().await;
    let failed = db
        .execute_control_write_with_post_commit_result(
            |tx| {
                tx.execute_batch(
                    "PRAGMA defer_foreign_keys=ON;
            INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at)
            VALUES('s','S','missing',0,1,1)",
                )?;
                bump_revision(tx)
            },
            move |_| {
                drop(guard);
                panic!("commit failed");
            },
        )
        .await;
    assert!(failed.is_err());
    assert!(lock.try_write().is_ok());
    Ok(())
}

#[tokio::test]
async fn priority_fifo_drains_even_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let db = StoryDbActor::with_capacity(dir.path().join("s"), vec![STORY_MIGRATION], 1).unwrap();
    let (a, b) = tokio::sync::oneshot::channel();
    let (c, d) = std::sync::mpsc::channel();
    let copy = db.clone();
    let first = tokio::spawn(async move {
        copy.execute_write(move |tx| {
            tx.execute_batch("CREATE TABLE marker(n INTEGER)")?;
            a.send(()).unwrap();
            d.recv_timeout(std::time::Duration::from_secs(4)).unwrap();
            Ok(())
        })
        .await
    });
    b.await.unwrap();
    let copy = db.clone();
    let normal = tokio::spawn(async move {
        copy.execute_read(|tx| {
            Ok(tx.query_row("SELECT sum(n) FROM marker", [], |r| r.get::<_, i64>(0))?)
        })
        .await
    });
    tokio::task::yield_now().await;
    assert!(matches!(
        db.execute_read(|_| Ok(())).await,
        Err(StoryCoreError::QueueFull)
    ));
    let mut tasks = vec![];
    for n in 0..3 {
        let copy = db.clone();
        tasks.push(tokio::spawn(async move {
            copy.execute_control_write(move |tx| {
                assert_eq!(
                    tx.query_row("SELECT COUNT(*) FROM marker", [], |r| r.get::<_, i32>(0))?,
                    n
                );
                tx.execute("INSERT INTO marker VALUES(?)", [n])?;
                Ok(())
            })
            .await
        }));
        tokio::task::yield_now().await;
    }
    let done = db.begin_close().unwrap();
    c.send(()).unwrap();
    first.await.unwrap().unwrap();
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    assert_eq!(normal.await.unwrap().unwrap(), 3);
    assert!(done.await.unwrap());
}
