use super::*;
use std::time::Instant;

/// Seeds a long story without the cost of writing it one entry at a time.
pub(super) async fn long_story(env: &Env, events: i64, chapters: i64) {
    let seed = format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<{events})
 INSERT INTO event(story_id,seq,uid,origin_uid,at_ms,real_at_ms,channel,kind,actor_id,actor_name,body)
 SELECT 's',i,'e'||i,'e'||i,i*60000,i*60000,
  CASE WHEN i%10=0 THEN 'dm:p_scale' ELSE 'scene' END,
  CASE WHEN i%2 THEN 'user' ELSE 'assistant' END,'y','Yuna',
  '사건 '||i||'. 항구에는 안개가 내렸고 유나는 등대 쪽으로 걸었다. '||printf('%.*c',CASE WHEN i%2 THEN 20 ELSE 260 END,'가') FROM n;
 INSERT OR IGNORE INTO story_cast VALUES('s','y',0),('s','m',0);
 INSERT INTO event_audience SELECT 's',seq,'y' FROM event WHERE story_id='s';
 INSERT INTO event_audience SELECT 's',seq,'m' FROM event WHERE story_id='s' AND seq%3;"
    );
    let summaries: serde_json::Map<_, _> = (1..=chapters)
        .map(|n| {
            (
                (events + n).to_string(),
                serde_json::json!({"text": format!("{n}장에서는 항구를 떠났다."), "off": false}),
            )
        })
        .collect();
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute_batch(&seed)?;
            for n in 1..=chapters {
                let after = events / (chapters + 1) * n;
                tx.execute(
                    "INSERT INTO event(story_id,seq,uid,origin_uid,at_ms,real_at_ms,channel,kind,body,meta_json) VALUES('s',?1,'c'||?1,'c'||?1,0,0,'scene','chapter','장',json_object('chapterAfterSeq',?2))",
                    (events + n, after),
                )?;
            }
            let meta = serde_json::json!({ "chapters": { "summaries": summaries } }).to_string();
            tx.execute("UPDATE story SET meta_json=? WHERE id='s'", [meta])?;
            Ok(())
        })
        .await
        .unwrap();
}

/// cargo test -p sandcastle --release --lib long_stories -- --ignored --nocapture
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures how long a prompt takes"]
async fn long_stories_are_ready_quickly() {
    for (events, chapters) in [(1_000, 0), (10_000, 0), (50_000, 0), (50_000, 30)] {
        let env = Env::new(None).await;
        long_story(&env, events, chapters).await;
        let mut times = vec![];
        let mut tokens = 0;
        for _ in 0..12 {
            let at = Instant::now();
            tokens = preview_prompt(&env.store, input("scale")).await.unwrap().input_tokens;
            times.push(at.elapsed().as_millis());
        }
        times.sort();
        println!(
            "{events} events, {chapters} chapters: median {} ms, worst {} ms, {tokens} tokens",
            times[6], times[11]
        );
        env.close().await;
    }
}

#[tokio::test]
async fn reading_only_the_end_sends_the_very_same_prompt() {
    for (events, chapters, cutoff) in [(30, 0, 0), (3_000, 0, 0), (3_000, 0, 2_950), (3_000, 0, 200), (3_000, 6, 0), (3_000, 6, 2_800)] {
        let env = Env::new(None).await;
        long_story(&env, events, chapters).await;
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute(
                    "INSERT INTO story_library_links(story_id,zone1_cutoff_seq,updated_at) VALUES('s',?1,0) ON CONFLICT DO UPDATE SET zone1_cutoff_seq=?1",
                    [cutoff],
                )?;
                // Some rows that never reach a prompt, near the end and at a chapter's edges.
                tx.execute("UPDATE event SET deleted=1 WHERE seq%97=0", [])?;
                tx.execute("UPDATE event SET kind='variables' WHERE seq%89=0", [])?;
                Ok(())
            })
            .await
            .unwrap();
        for memory_summaries in [true, false] {
            let patch = crate::app_settings::AppSettingsPatchV1 {
                memory_summaries: Some(memory_summaries),
                ..Default::default()
            };
            env.store.settings.update(patch).unwrap();
            let [short, whole] = prompt::tests::both_ways(&env.store, input("scale")).await;
            assert!(short == whole, "{events} {chapters} {cutoff} {memory_summaries}");
        }
        env.close().await;
    }
}
