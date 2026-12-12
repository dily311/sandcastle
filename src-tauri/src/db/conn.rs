use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use std::path::{Path, PathBuf};
use std::str::FromStr;

pub type DbPool = SqlitePool;

/// 마이그레이션 전 DB 사본을 두는 폴더 (앱 데이터 폴더 안, 백업에는 넣지 않음 — ADR-008)
pub const MIGRATION_BACKUP_DIR: &str = "migration-backups";
/// 남겨 둘 사본 수 (오래된 것부터 지움)
const MIGRATION_BACKUP_KEEP: usize = 3;

pub async fn init_pool(app_data_dir: PathBuf) -> Result<DbPool, sqlx::Error> {
    std::fs::create_dir_all(&app_data_dir).ok();
    let db_path = app_data_dir.join("app.db");

    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
        .create_if_missing(true)
        .foreign_keys(true)
        // 쓰기 잠금을 기다리는 시간. sqlx 기본 5초는 쓰기가 몰리면(휴지통 옮기기 여러 개, 기기가 느릴 때) 모자라
        // 뒤 차례가 "데이터베이스가 사용 중"으로 실패했다. 잠금이 겹칠 때만 기다리므로 평소 속도와는 상관없다
        .busy_timeout(std::time::Duration::from_secs(30));

    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(opts).await?;

    // 적용할 마이그레이션이 있으면 먼저 사본을 만든다 (1-B-2). 실패해도 앱은 연다(로그만)
    match backup_before_migrations(&pool, &app_data_dir).await {
        Ok(Some(p)) => eprintln!("[db] 마이그레이션 전 사본: {}", p.display()),
        Ok(None) => {}
        Err(e) => eprintln!("[db] 마이그레이션 전 사본을 만들지 못함 (계속 진행): {e}"),
    }

    if adopt_merged_migrations(&pool).await? {
        eprintln!("[db] 합치기 전 마이그레이션 기록을 1.0 기준판으로 바꿈");
    }
    sqlx::migrate!("src/db/migrations").run(&pool).await?;
    Ok(pool)
}

/// 1.0 동결: ALTER·데이터 고치기를 맥락별 CREATE 파일로 합친 기준판(1000~1015)의 앞 판 버전 목록.
/// 이것이 모두 적용된 DB는 스키마가 기준판과 같다 (같은 열 순서·인덱스·트리거·기본 행 — 두 판을 돌려 비교함).
/// 기준판은 버전을 1000부터 매겨 옛 최댓값(947)보다 커서, 동기화·백업의 "더 새 스키마" 비교가 그대로 맞는다.
/// 내 기기들이 기준판으로 한 번씩 연 뒤 이 목록과 아래 함수를 지운다.
const PRE_MERGE_VERSIONS: &[i64] = &[
    1, 2, 14, 100, 101, 102, 110, 121, 122, 125, 126, 127, 130, 140, 145, 146, 148, 200, 201, 202, 900, 901, 910, 911, 912, 913, 914, 920, 921, 930, 931, 932,
    933, 940, 941, 942, 943, 944, 945, 946, 947,
];

/// 기준판의 마지막 버전. 이보다 뒤 마이그레이션은 기준판 뒤에 생긴 것이라 옛 DB에도 실제로 돌려야 한다
/// (기록만 바꾸면 그 스키마 변경이 빠진 채 적용된 것으로 남는다). 1.0 뒤로는 1016부터 차례로 붙인다
const MERGED_LAST_VERSION: i64 = 1015;

/// 적용된 버전 목록이 합치기 전 판 전체인가 (백업 복원 검사에도 씀: 그런 백업은 열 때 기록이 바뀐다)
pub fn is_pre_merge(applied: &[i64]) -> bool {
    let mut v = applied.to_vec();
    v.sort_unstable();
    v == PRE_MERGE_VERSIONS
}

/// 합치기 전 판이 모두 적용된 DB면 `_sqlx_migrations` 기록만 합친 판(버전·체크섬)으로 바꾼다. 바꿨으면 true.
/// 스키마는 건드리지 않는다. 일부만 적용된 옛 DB는 그대로 두어 sqlx가 거부한다 (옛 판으로 한 번 열어 끝까지 올린 뒤 다시)
pub async fn adopt_merged_migrations(pool: &DbPool) -> Result<bool, sqlx::Error> {
    let has_table: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')")
        .fetch_one(pool)
        .await?;
    if !has_table {
        return Ok(false);
    }
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success = 1")
        .fetch_all(pool)
        .await?;
    if !is_pre_merge(&applied) {
        return Ok(false);
    }
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM _sqlx_migrations").execute(&mut *tx).await?;
    for m in sqlx::migrate!("src/db/migrations")
        .migrations
        .iter()
        .filter(|m| m.version <= MERGED_LAST_VERSION)
    {
        sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, ?, 1, ?, 0)")
            .bind(m.version)
            .bind(m.description.as_ref())
            .bind(m.checksum.as_ref())
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// 이미 쓰던 DB에 이 빌드의 새 마이그레이션이 있으면 `migration-backups/app-<시각>-v<지금 버전>.db`로 사본을 만든다.
/// 새로 만든 DB(적용된 마이그레이션 없음)는 건너뛴다. 사본은 최근 몇 개만 남긴다
pub async fn backup_before_migrations(pool: &DbPool, app_data_dir: &Path) -> Result<Option<PathBuf>, sqlx::Error> {
    let has_table: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')")
        .fetch_one(pool)
        .await?;
    if !has_table {
        return Ok(None);
    }
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success = 1")
        .fetch_all(pool)
        .await?;
    let Some(current) = applied.iter().max().copied() else { return Ok(None) };
    let pending = schema_migrations().iter().any(|(v, _)| !applied.contains(v));
    if !pending {
        return Ok(None);
    }

    let dir = app_data_dir.join(MIGRATION_BACKUP_DIR);
    std::fs::create_dir_all(&dir).map_err(sqlx::Error::Io)?;
    let out = dir.join(format!("app-{}-v{current}.db", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    // VACUUM INTO: 열린 DB에서도 일관된 사본 (WAL 내용 포함)
    sqlx::query("VACUUM INTO ?").bind(out.to_string_lossy().to_string()).execute(pool).await?;
    prune_migration_backups(&dir);
    Ok(Some(out))
}

/// 오래된 사본 지우기 (이름에 시각이 들어 있어 이름순 = 시간순)
fn prune_migration_backups(dir: &Path) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = read
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "db") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-")))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(MIGRATION_BACKUP_KEEP);
    for p in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// 이 빌드에 포함된 마이그레이션 (버전, 체크섬). 백업 복원 전 호환성 검사에 쓴다.
pub fn schema_migrations() -> Vec<(i64, Vec<u8>)> {
    sqlx::migrate!("src/db/migrations")
        .migrations
        .iter()
        .map(|m| (m.version, m.checksum.to_vec()))
        .collect()
}

/// 이 빌드의 최신 스키마 버전
pub fn latest_schema_version() -> i64 {
    schema_migrations().iter().map(|(v, _)| *v).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backups(base: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(base.join(MIGRATION_BACKUP_DIR))
            .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    #[tokio::test]
    async fn copies_db_only_when_migrations_are_pending() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("appdata");

        // 새 DB: 사본 없음
        let pool = init_pool(base.clone()).await.unwrap();
        assert!(backups(&base).is_empty());
        sqlx::query("INSERT INTO characters (id, name, created_at, updated_at) VALUES ('c1', 'Keep', 0, 0)")
            .execute(&pool)
            .await
            .unwrap();
        // 최신이면 사본 없음
        assert!(backup_before_migrations(&pool, &base).await.unwrap().is_none());

        // 마지막 마이그레이션이 안 된 상태로 되돌려 "업데이트한 앱"을 흉내
        let latest = latest_schema_version();
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = ?")
            .bind(latest)
            .execute(&pool)
            .await
            .unwrap();
        let copy = backup_before_migrations(&pool, &base).await.unwrap().expect("사본");
        assert!(copy.file_name().unwrap().to_string_lossy().ends_with(&format!(
            "-v{}.db",
            schema_migrations().iter().map(|(v, _)| *v).filter(|v| *v < latest).max().unwrap()
        )));
        let snap = SqlitePoolOptions::new()
            .connect_with(SqliteConnectOptions::new().filename(&copy).read_only(true))
            .await
            .unwrap();
        let name: String = sqlx::query_scalar("SELECT name FROM characters WHERE id = 'c1'")
            .fetch_one(&snap)
            .await
            .unwrap();
        assert_eq!(name, "Keep");
        snap.close().await;

        // 최근 3개만 남김
        for i in 0..5 {
            std::fs::write(base.join(MIGRATION_BACKUP_DIR).join(format!("app-2000010{i}-000000-v1.db")), "x").unwrap();
        }
        prune_migration_backups(&base.join(MIGRATION_BACKUP_DIR));
        let left = backups(&base);
        assert_eq!(left.len(), MIGRATION_BACKUP_KEEP);
        assert!(left.contains(&copy), "가장 최근 사본은 남음");
    }

    #[tokio::test]
    async fn pre_merge_db_gets_merged_migration_records_once() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("appdata");
        std::fs::create_dir_all(&base).unwrap();
        // 합치기 전 판의 스키마 = 합친 판의 마지막 버전까지 돌린 스키마 (그 뒤 마이그레이션은 아직 안 돈 상태)
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", base.join("app.db").display()))
            .unwrap()
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await.unwrap();
        let mut old = sqlx::migrate!("src/db/migrations");
        old.migrations = old
            .migrations
            .iter()
            .filter(|m| m.version <= MERGED_LAST_VERSION)
            .cloned()
            .collect::<Vec<_>>()
            .into();
        old.run(&pool).await.unwrap();
        // 합치기 전 판이 모두 적용된 기록을 흉내 (체크섬은 지금 판과 다름)
        sqlx::query("DELETE FROM _sqlx_migrations").execute(&pool).await.unwrap();
        for v in PRE_MERGE_VERSIONS {
            sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?, 'old', 1, x'00', 0)")
                .bind(v)
                .execute(&pool)
                .await
                .unwrap();
        }
        assert!(sqlx::migrate!("src/db/migrations").run(&pool).await.is_err(), "그대로면 sqlx가 거부");
        pool.close().await;

        // 다시 열면 기록을 바꾸고 정상으로 열림, 그 뒤로는 바꾸지 않음
        let pool = init_pool(base.clone()).await.unwrap();
        let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(applied, schema_migrations().iter().map(|(v, _)| *v).collect::<Vec<_>>());
        // 합친 뒤에 생긴 마이그레이션은 기록만 바뀐 것이 아니라 실제로 돌았다
        let has_host: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_table_info('conversations') WHERE name = 'host_conversation_id'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(has_host, 1);
        assert!(!adopt_merged_migrations(&pool).await.unwrap());
        assert!(!is_pre_merge(&applied));
    }
}
