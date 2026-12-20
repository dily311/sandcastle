use story_core::*;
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
