//! memory.db — 임베딩 벡터와 chunk·기억 그래프 노드 벡터 표 (ADR-015, ADR-042).
//! `app.db`와 분리된 파일이라 백업·동기화·휴지통이 보지 못한다.
//! 파생 데이터라 지우거나 깨져도 다시 색인하면 된다. 처음 쓸 때 연다(플러그인이 꺼져 있으면 열지 않음).
use std::{path::PathBuf, str::FromStr};

use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};
use tokio::sync::Mutex;

use crate::error::{AppError, Result};

/// 임베딩 벡터 역할 (ADR-042: 쿼리/문서 접두사 분리를 캐시 키에 반영)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorRole {
    Doc,
    Query,
}

impl VectorRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Doc => "doc",
            Self::Query => "query",
        }
    }
}

/// memory_graph 파생 노드 벡터 종류 (활성 노드 vs 삭제 재추출 차단용 tombstone)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeVectorKind {
    Node,
    Tombstone,
}

impl NodeVectorKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Tombstone => "tombstone",
        }
    }
}

const SCHEMA_V2: &str = "
CREATE TABLE IF NOT EXISTS vectors (
  model_key TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'doc' CHECK (role IN ('doc', 'query')),
  text_hash TEXT NOT NULL,
  dim INTEGER NOT NULL,
  vector BLOB NOT NULL,
  PRIMARY KEY (model_key, role, text_hash)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS chunks (
  id INTEGER PRIMARY KEY,
  conversation_id TEXT NOT NULL,
  first_message_id TEXT NOT NULL,
  last_message_id TEXT NOT NULL,
  text_hash TEXT NOT NULL,
  model_key TEXT NOT NULL,
  closed INTEGER NOT NULL,
  tokens INTEGER NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE (conversation_id, first_message_id, model_key)
);
CREATE INDEX IF NOT EXISTS chunks_model ON chunks (model_key, conversation_id);
CREATE TABLE IF NOT EXISTS node_vectors (
  node_id TEXT NOT NULL,
  model_key TEXT NOT NULL,
  text_hash TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'node' CHECK (kind IN ('node', 'tombstone')),
  updated_at INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (node_id, model_key)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_node_vectors_kind ON node_vectors (model_key, kind);
CREATE INDEX IF NOT EXISTS idx_node_vectors_hash ON node_vectors (model_key, text_hash);
PRAGMA user_version = 2;
";

pub struct MemoryStore {
    path: PathBuf,
    pool: Mutex<Option<SqlitePool>>,
}

impl MemoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path, pool: Mutex::new(None) }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn file_bytes(&self) -> u64 {
        std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0)
    }

    async fn open(&self) -> Result<SqlitePool> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", self.path.display()))?.create_if_missing(true);
        let pool = SqlitePoolOptions::new().max_connections(2).connect_with(opts).await?;
        migrate_schema(&pool).await?;
        Ok(pool)
    }

    /// 없으면 만든다 (색인·검색처럼 실제로 쓰는 순간에만)
    pub async fn pool(&self) -> Result<SqlitePool> {
        let mut g = self.pool.lock().await;
        if g.is_none() {
            *g = Some(self.open().await?);
        }
        Ok(g.as_ref().expect("방금 열었음").clone())
    }

    /// 파일이 있을 때만 연다 (상태 보기·미리보기가 파일을 만들지 않게).
    /// wipe()와의 경합으로 빈 DB 파일이 재생성되지 않도록 pool 뮤텍스 안에서 존재 여부를 확인한다.
    pub async fn pool_if_exists(&self) -> Result<Option<SqlitePool>> {
        let mut g = self.pool.lock().await;
        if let Some(p) = g.as_ref() {
            return Ok(Some(p.clone()));
        }
        if !self.exists() {
            return Ok(None);
        }
        let p = self.open().await?;
        *g = Some(p.clone());
        Ok(Some(p))
    }

    /// 전부 지우기: 연결을 닫고 파일을 지운다
    pub async fn wipe(&self) -> Result<()> {
        let mut g = self.pool.lock().await;
        if let Some(p) = g.take() {
            p.close().await;
        }
        for suffix in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{suffix}", self.path.display()));
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(AppError::io(format!("메모리 파일을 지우지 못함: {e}"))),
            }
        }
        Ok(())
    }
}

/// PRAGMA user_version만 신뢰하지 않고 sqlite_master + pragma_table_info(vectors)로 실제 스키마를 확인한다.
/// user_version = 0이지만 구버전 vectors(role 컬럼 없음)가 존재하는 DB도 무손실로 v2(role = 'doc') 이관한다.
async fn migrate_schema(pool: &SqlitePool) -> Result<()> {
    let has_vectors: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'vectors'")
        .fetch_one(pool)
        .await?;

    if has_vectors > 0 {
        let cols: Vec<String> = sqlx::query_scalar("SELECT name FROM pragma_table_info('vectors')").fetch_all(pool).await?;
        if !cols.iter().any(|c| c == "role") {
            let mut tx = pool.begin().await?;
            sqlx::query(
                "CREATE TABLE vectors_v2 (
                   model_key TEXT NOT NULL,
                   role TEXT NOT NULL DEFAULT 'doc' CHECK (role IN ('doc', 'query')),
                   text_hash TEXT NOT NULL,
                   dim INTEGER NOT NULL,
                   vector BLOB NOT NULL,
                   PRIMARY KEY (model_key, role, text_hash)
                 ) WITHOUT ROWID",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO vectors_v2 (model_key, role, text_hash, dim, vector)
                 SELECT model_key, 'doc', text_hash, dim, vector FROM vectors",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("DROP TABLE vectors").execute(&mut *tx).await?;
            sqlx::query("ALTER TABLE vectors_v2 RENAME TO vectors").execute(&mut *tx).await?;
            tx.commit().await?;
        }
    }

    sqlx::raw_sql(SCHEMA_V2).execute(pool).await?;
    Ok(())
}

/// 그래프 노드의 벡터 매핑을 저장/갱신한다 (vectors 캐시 본체와 함께)
pub async fn upsert_node_vector(
    pool: &SqlitePool,
    node_id: &str,
    model_key: &str,
    text_hash: &str,
    vec: &[f32],
    kind: NodeVectorKind,
    now_ms: i64,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("INSERT OR REPLACE INTO vectors (model_key, role, text_hash, dim, vector) VALUES (?, ?, ?, ?, ?)")
        .bind(model_key)
        .bind(VectorRole::Doc.as_str())
        .bind(text_hash)
        .bind(vec.len() as i64)
        .bind(encode_vector(vec))
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO node_vectors (node_id, model_key, text_hash, kind, updated_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(node_id, model_key) DO UPDATE SET
           text_hash = excluded.text_hash,
           kind = excluded.kind,
           updated_at = excluded.updated_at",
    )
    .bind(node_id)
    .bind(model_key)
    .bind(text_hash)
    .bind(kind.as_str())
    .bind(now_ms)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// 그래프 노드의 벡터 종류(node ↔ tombstone)만 전환한다
pub async fn mark_node_vector_kind(pool: &SqlitePool, node_id: &str, kind: NodeVectorKind, now_ms: i64) -> Result<u64> {
    let r = sqlx::query("UPDATE node_vectors SET kind = ?, updated_at = ? WHERE node_id = ?")
        .bind(kind.as_str())
        .bind(now_ms)
        .bind(node_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected())
}

/// 특정 그래프 노드의 벡터 매핑을 제거한다
pub async fn delete_node_vector(pool: &SqlitePool, node_id: &str) -> Result<u64> {
    let r = sqlx::query("DELETE FROM node_vectors WHERE node_id = ?").bind(node_id).execute(pool).await?;
    Ok(r.rows_affected())
}

/// 그래프 노드 벡터 인덱스만 전부 비운다 (원문 chunks 캐시는 보존 — 언제든 재구축 가능)
pub async fn clear_node_vectors(pool: &SqlitePool) -> Result<u64> {
    let r = sqlx::query("DELETE FROM node_vectors").execute(pool).await?;
    Ok(r.rows_affected())
}

/// 길이 1로 맞춘다. 길이가 0이거나 숫자가 아닌 값이 있으면 false
pub fn normalize(v: &mut [f32]) -> bool {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if !n.is_finite() || n == 0.0 {
        return false;
    }
    v.iter_mut().for_each(|x| *x /= n);
    true
}

pub fn encode_vector(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// 정렬을 가정하지 않고 4바이트씩 읽는다 (BLOB은 정렬이 보장되지 않음)
pub fn decode_vector(b: &[u8]) -> Option<Vec<f32>> {
    if !b.len().is_multiple_of(4) {
        return None;
    }
    Some(b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_round_trip_and_normalize() {
        let mut v = vec![3.0, 4.0];
        assert!(normalize(&mut v));
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        assert!(!normalize(&mut [0.0, 0.0]) && !normalize(&mut [f32::NAN, 1.0]));
        let back = decode_vector(&encode_vector(&v)).unwrap();
        assert_eq!(back, v);
        assert!(decode_vector(&[1, 2, 3]).is_none());
        assert!((dot(&v, &v) - 1.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn opens_lazily_and_wipes() {
        let dir = tempfile::tempdir().unwrap();
        let s = MemoryStore::new(dir.path().join("memory.db"));
        assert!(!s.exists() && s.pool_if_exists().await.unwrap().is_none(), "열지 않으면 파일도 없음");
        let p = s.pool().await.unwrap();
        sqlx::query("INSERT INTO vectors (model_key, role, text_hash, dim, vector) VALUES ('m','doc','h',1,x'00000000')")
            .execute(&p)
            .await
            .unwrap();
        assert!(s.exists() && s.pool_if_exists().await.unwrap().is_some());
        s.wipe().await.unwrap();
        assert!(!s.exists());
        // 지운 뒤 다시 쓰면 빈 새 파일
        let p = s.pool().await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM vectors").fetch_one(&p).await.unwrap();
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn migrates_v1_and_user_version_zero_with_existing_vectors() {
        for initial_version in [0i64, 1i64] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("memory.db");
            // 구버전 vectors(role 컬럼 없음)를 먼저 만들어 둔다
            let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))
                .unwrap()
                .create_if_missing(true);
            let raw = SqlitePoolOptions::new().max_connections(1).connect_with(opts).await.unwrap();
            let legacy_sql = if initial_version == 0 {
                "CREATE TABLE vectors (
                   model_key TEXT NOT NULL,
                   text_hash TEXT NOT NULL,
                   dim INTEGER NOT NULL,
                   vector BLOB NOT NULL,
                   PRIMARY KEY (model_key, text_hash)
                 ) WITHOUT ROWID;
                 INSERT INTO vectors VALUES ('m1', 'h1', 2, x'0000803f00000000');
                 PRAGMA user_version = 0;"
            } else {
                "CREATE TABLE vectors (
                   model_key TEXT NOT NULL,
                   text_hash TEXT NOT NULL,
                   dim INTEGER NOT NULL,
                   vector BLOB NOT NULL,
                   PRIMARY KEY (model_key, text_hash)
                 ) WITHOUT ROWID;
                 INSERT INTO vectors VALUES ('m1', 'h1', 2, x'0000803f00000000');
                 PRAGMA user_version = 1;"
            };
            sqlx::raw_sql(legacy_sql).execute(&raw).await.unwrap();
            raw.close().await;

            // MemoryStore가 무손실로 v2(role='doc') 이관해야 한다
            let store = MemoryStore::new(path);
            let pool = store.pool().await.unwrap();
            let ver: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(&pool).await.unwrap();
            assert_eq!(ver, 2, "initial_version={initial_version}");
            let (role, dim): (String, i64) = sqlx::query_as("SELECT role, dim FROM vectors WHERE model_key = 'm1' AND text_hash = 'h1'")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(role, "doc");
            assert_eq!(dim, 2);

            // 같은 (model_key, text_hash)에 role='query'도 충돌 없이 저장 가능해야 한다
            sqlx::query("INSERT INTO vectors (model_key, role, text_hash, dim, vector) VALUES ('m1', 'query', 'h1', 2, x'000000000000803f')")
                .execute(&pool)
                .await
                .unwrap();

            // node_vectors 정상 동작 확인
            upsert_node_vector(&pool, "n1", "m1", "nh1", &[1.0, 0.0], NodeVectorKind::Node, 100)
                .await
                .unwrap();
            assert_eq!(mark_node_vector_kind(&pool, "n1", NodeVectorKind::Tombstone, 200).await.unwrap(), 1);
            let kind: String = sqlx::query_scalar("SELECT kind FROM node_vectors WHERE node_id = 'n1'")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(kind, "tombstone");
            assert_eq!(clear_node_vectors(&pool).await.unwrap(), 1);
        }
    }
}
