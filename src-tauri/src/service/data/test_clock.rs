//! 시험용 "시계가 넘어갈 때까지 기다리기" (1-K-2).
//!
//! 동기화는 밀리초 시각(`updated_at`·지운 기록·받은 시각)을 비교한다. 시각은 Rust(`chrono`)와 SQLite 트리거
//! (`julianday('now')`) 두 곳에서 찍히는데, Windows에서 SQLite의 시계는 눈금이 굵어(약 15ms) 4ms 쉬어도 같은 값이
//! 나올 수 있었다(부하가 크면 가끔 실패). 트리거의 시계는 바꿀 수 없으니, 두 시계가 모두 앞의 값을 넘을 때까지 기다린다.
use sqlx::SqlitePool;

async fn sqlite_now(db: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)")
        .fetch_one(db)
        .await
        .unwrap()
}

/// 지금 찍히는 시각보다 뒤의 시각이 두 시계 모두에서 나올 때까지 기다린다
pub(crate) async fn tick(db: &SqlitePool) {
    let start = sqlite_now(db).await.max(chrono::Utc::now().timestamp_millis());
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        if sqlite_now(db).await > start && chrono::Utc::now().timestamp_millis() > start {
            return;
        }
    }
}
