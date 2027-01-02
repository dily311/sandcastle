use super::*;
use std::time::Instant;

/// `ENTRIES=200000 PICTURES=6000 cargo test -p sync-core --release a_life -- --ignored --nocapture`
#[tokio::test]
#[ignore = "measures how long much data takes"]
async fn a_life_of_messages_fits() {
    let size = |name, usual: u32| std::env::var(name).map_or(usual, |n| n.parse().unwrap());
    let (entries, pictures) = (size("ENTRIES", 20_000), size("PICTURES", 600));
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    let started = Instant::now();
    a.db.execute_write(move |tx| {
        for n in 0..entries {
            let body = sha(&n.to_string().into_bytes()).repeat(8);
            let story = format!("s{}", n / 20_000);
            if n % 20_000 == 0 {
                tx.execute(
                    "INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES(?,'t',0,1,1)",
                    [&story],
                )?;
            }
            tx.prepare_cached("INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES(?,?,?,0,1,'scene','user',?)")?
                .execute(params![story, n % 20_000 + 1, format!("u{n}"), body])?;
        }
        Ok(())
    })
    .await
    .unwrap();
    let home = a.data_dir.clone();
    let blobs: Vec<_> = (0..pictures)
        .map(|n| Blob::stage(&home, "image/png", format!("picture {n}").as_bytes()).unwrap())
        .collect();
    a.db.execute_write(move |tx| blobs.iter().try_for_each(|b| b.register(tx)))
        .await
        .unwrap();
    println!("made in {:?}", started.elapsed());
    for (who, ctx) in [("a", &a), ("b", &b), ("a", &a), ("b", &b)] {
        let at = Instant::now();
        let r = sync(ctx, &target, "full", false).await.unwrap();
        println!(
            "{who}: {:?} sent {} received {} up {} down {} merged {}",
            at.elapsed(),
            r["piecesSent"],
            r["piecesReceived"],
            r["blobsUploaded"],
            r["blobsDownloaded"],
            r["eventsMerged"]
        );
    }
    a.db.execute_write(|tx| crate::tests::append(tx, "s", "one more"))
        .await
        .unwrap();
    for (who, ctx) in [("a", &a), ("b", &b)] {
        let at = Instant::now();
        let r = sync(ctx, &target, "full", false).await.unwrap();
        println!(
            "one more, {who}: {:?} sent {} received {}",
            at.elapsed(),
            r["piecesSent"],
            r["piecesReceived"]
        );
    }
    let sizes: Vec<_> = target.list("pieces/").await.unwrap();
    println!(
        "{} pieces, {} KiB on average, {} KiB at most",
        sizes.len(),
        sizes.iter().map(|e| e.size).sum::<u64>() / sizes.len() as u64 / 1024,
        sizes.iter().map(|e| e.size).max().unwrap() / 1024
    );
    let (out, there) = (tempdir().unwrap(), tempdir().unwrap());
    let path = out.path().join("all.scbackup");
    let at = Instant::now();
    let home = a.data_dir.clone();
    let taken =
        a.db.execute_read(move |tx| crate::backup::snapshot(tx, &home, &Default::default()));
    let done = crate::backup::export(taken.await.unwrap(), &a.data_dir, &path, Some("p")).unwrap();
    println!(
        "backup: {:?}, {} MiB, {}% used",
        at.elapsed(),
        done.byte_len >> 20,
        done.used_percent
    );
    let at = Instant::now();
    let archive = crate::backup::read(there.path(), &path, Some("p")).unwrap();
    println!("read back in {:?}", at.elapsed());
    archive.stage(there.path()).unwrap();
    let (_h3, c) = device();
    let back =
        c.db.execute_control_write(move |tx| crate::backup::replace(tx, archive));
    assert_eq!(back.await.unwrap().events_restored, entries + 2);
    println!("restored in {:?}", at.elapsed());
}
