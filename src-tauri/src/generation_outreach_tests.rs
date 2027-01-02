use super::phase4::{loopback, reply};
use super::phone::daily;
use super::*;
use crate::outreach::{ask, look};

const FREE: &str = r#"[{"days":[1],"from":"00:00","to":"00:01","status":"free"}]"#;

/// First messages without quiet hours, that nobody holds back.
fn allow(tx: &Tx<'_>, story: &str) -> s::Result<()> {
    let policy = s::schedule::Policy {
        enabled: true,
        start: 0,
        end: 0,
        cooldown: 0,
        debounce: 0,
        max: 9,
        chat: 1000,
    };
    s::schedule::set_policy(tx, story, &policy).map(drop)
}
/// Without anyone to answer, a look has to end by itself.
async fn quiet_look(env: &Env) {
    let look = look(env.store.clone(), env.mgr.clone());
    tokio::time::timeout(Duration::from_secs(3), look).await.expect("nothing was asked of a model");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn everyone_gets_a_week_once_and_a_failure_is_not_paid_for_again() {
    let env = daily().await;
    let server = loopback(&env).await;
    quiet_look(&env).await;
    assert_eq!(
        env.count("SELECT count(*) FROM scheduled_events").await,
        0,
        "nothing happens until it is allowed"
    );
    drop(server);

    env.store.db.execute_write(|tx| allow(tx, "daily-m")).await.unwrap();
    // Nobody writes yet, so that only the weeks are asked for.
    env.sql("UPDATE proactive_policies SET max_daily_proactive=0").await;
    let tried = "SELECT json_array_length(meta_json,'$.routinesAsked') FROM story WHERE id='daily-m'";
    let offline = ask(&env.store, &env.mgr, "daily-m".into(), Default::default()).await.unwrap_err();
    assert_eq!(offline.code(), "PROVIDER_UNREACHABLE");
    assert_eq!(env.count(tried).await, 0, "without a connection nobody was asked");

    let server = loopback(&env).await;
    let (store, mgr) = (env.store.clone(), env.mgr.clone());
    let asked = tokio::spawn(async move { ask(&store, &mgr, "daily-m".into(), Default::default()).await });
    reply(&server, 200, FREE).await;
    reply(&server, 200, "I cannot do that.").await;
    assert_eq!(asked.await.unwrap().unwrap_err().code(), "ROUTINE_UNREADABLE");
    assert_eq!(env.count("SELECT count(DISTINCT person_id) FROM character_routines").await, 1);
    assert_eq!(env.count(tried).await, 2, "who was taken off the contacts is not asked for");
    quiet_look(&env).await;
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status!='released'").await, 2);
    env.close().await;
}

/// NovelAI allows only what a person starts. Whoever got no week for it is asked for again with another provider.
#[tokio::test]
async fn no_week_is_written_by_itself_with_novelai() {
    let env = daily().await;
    env.sql("UPDATE provider_profiles SET provider_kind='novelai',default_model='glm-4-6',base_url='' WHERE id='p'")
        .await;
    env.store.db.execute_write(|tx| allow(tx, "daily-m")).await.unwrap();
    env.sql("UPDATE proactive_policies SET max_daily_proactive=0").await;
    let refused = ask(&env.store, &env.mgr, "daily-m".into(), Default::default()).await.unwrap_err();
    assert_eq!(refused.code(), "PROVIDER_MANUAL_ONLY");
    let tried = "SELECT count(*) FROM story WHERE id='daily-m' AND json_type(meta_json,'$.routinesAsked') IS NOT NULL";
    assert_eq!(env.count(tried).await, 0);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.close().await;
}

#[tokio::test]
async fn someone_writes_first_in_the_newest_story_and_on_the_phone() {
    let env = daily().await;
    env.store
        .db
        .execute_write(|tx| {
            for story in ["daily-m", "old", "new"] {
                if story != "daily-m" {
                    tx.execute(
                        "INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES(?1,?1,'m',0,0,0)",
                        [story],
                    )?;
                    s::add_cast_member(tx, story, "y")?;
                    let room = s::ThreadInput {
                        id: None,
                        story_id: story.into(),
                        channel: "dm:new".into(),
                        kind: "dm".into(),
                        title: "y".into(),
                        participants: vec!["m".into(), "y".into()],
                        muted: false,
                    };
                    s::upsert_thread(tx, room)?;
                }
                allow(tx, story)?;
                tx.execute(
                    "UPDATE story SET meta_json=json_set(meta_json,'$.routinesAsked',json('[\"y\",\"n\"]')),updated_at=?2 WHERE id=?1",
                    (story, if story == "new" { i64::MAX / 2 } else { 5 }),
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    quiet_look(&env).await;
    let by_story = "SELECT count(*) FROM scheduled_events WHERE kind='proactive_dm' AND story_id=";
    assert_eq!(env.count(Box::leak(format!("{by_story}'new'").into_boxed_str())).await, 1);
    assert_eq!(
        env.count(Box::leak(format!("{by_story}'daily-m'").into_boxed_str())).await,
        1,
        "one person at a time"
    );
    assert_eq!(
        env.count(Box::leak(format!("{by_story}'old'").into_boxed_str())).await,
        0,
        "a story that was left alone stays quiet"
    );
    assert_eq!(env.count("SELECT count(*) FROM scheduled_events WHERE actor_id='gone'").await, 0);
    env.close().await;
}
