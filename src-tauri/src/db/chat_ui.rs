//! 대화 화면용 쿼리: 폴더, 대화별 설정, 이름/고정/이동, 분기, 보낸 프롬프트 기록
use sqlx::{Error, Executor, Sqlite, SqlitePool};
use uuid::Uuid;

use crate::models::conversation::{ConversationFolder, ConversationOptions, Message, MessageInput, MessageRow};

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ---------- 폴더 ----------
pub async fn list_folders<'e, E>(executor: E, character_id: &str) -> Result<Vec<ConversationFolder>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_as::<_, ConversationFolder>("SELECT * FROM conversation_folders WHERE character_id = ? ORDER BY sort_order, created_at")
        .bind(character_id)
        .fetch_all(executor)
        .await
}

pub async fn create_folder(pool: &SqlitePool, character_id: &str, name: &str) -> Result<ConversationFolder, Error> {
    let next: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM conversation_folders WHERE character_id = ?")
        .bind(character_id)
        .fetch_one(pool)
        .await?;
    let folder = ConversationFolder {
        id: Uuid::new_v4().to_string(),
        character_id: character_id.to_string(),
        name: name.to_string(),
        sort_order: next,
        created_at: now(),
        updated_at: now(),
    };
    sqlx::query("INSERT INTO conversation_folders (id,character_id,name,sort_order,created_at,updated_at) VALUES (?,?,?,?,?,?)")
        .bind(&folder.id)
        .bind(&folder.character_id)
        .bind(&folder.name)
        .bind(folder.sort_order)
        .bind(folder.created_at)
        .bind(folder.updated_at)
        .execute(pool)
        .await?;
    Ok(folder)
}

pub async fn rename_folder<'e, E>(executor: E, id: &str, name: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE conversation_folders SET name = ?, updated_at = ? WHERE id = ?")
        .bind(name)
        .bind(now())
        .bind(id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

/// 폴더만 지운다. 안의 대화는 폴더 밖으로 (FK ON DELETE SET NULL)
pub async fn delete_folder<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("DELETE FROM conversation_folders WHERE id = ?").bind(id).execute(executor).await?;
    Ok(r.rows_affected() != 0)
}

// ---------- 대화 ----------
pub async fn rename_conversation<'e, E>(executor: E, id: &str, title: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE conversations SET title = ? WHERE id = ?")
        .bind(title)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

pub async fn set_pinned<'e, E>(executor: E, id: &str, pinned: bool) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE conversations SET pinned = ? WHERE id = ?")
        .bind(pinned)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

/// 캐릭터 통계 (5-E-12)
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterStats {
    /// 대화방 수 (폰 대화 포함)
    pub conversations: i64,
    pub messages: i64,
    /// 누적 대화 시간(초): 같은 대화의 이어진 메시지 사이가 30분 이하면 그 사이를 대화한 시간으로 센다
    pub chat_seconds: i64,
    /// 요일별 메시지 수 (0 = 일요일 … 6 = 토요일, 사용자 시간대)
    pub weekdays: Vec<i64>,
    pub first_at: Option<i64>,
    pub last_at: Option<i64>,
}

/// 대화가 끊겼다고 보는 간격
pub const CHAT_GAP_MS: i64 = 30 * 60 * 1000;

/// `tz_offset_min`: 사용자 시간대의 UTC와의 차이(분, 한국 +540) — 요일을 그 시간대로 센다
pub async fn character_stats(db: &crate::db::conn::DbPool, character_id: &str, tz_offset_min: i64) -> Result<CharacterStats, Error> {
    let conversations: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM conversations WHERE character_id = ?")
        .bind(character_id)
        .fetch_one(db)
        .await?;
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT m.conversation_id, m.created_at FROM messages m JOIN conversations c ON c.id = m.conversation_id
         WHERE c.character_id = ? ORDER BY m.conversation_id, m.created_at",
    )
    .bind(character_id)
    .fetch_all(db)
    .await?;
    Ok(stats_from(conversations, &rows, tz_offset_min))
}

fn stats_from(conversations: i64, rows: &[(String, i64)], tz_offset_min: i64) -> CharacterStats {
    let mut s = CharacterStats {
        conversations,
        messages: rows.len() as i64,
        weekdays: vec![0; 7],
        ..Default::default()
    };
    let mut prev: Option<(&str, i64)> = None;
    for (conv, at) in rows {
        let local_days = (at + tz_offset_min * 60_000).div_euclid(86_400_000);
        // 1970-01-01은 목요일(4)
        s.weekdays[((local_days + 4).rem_euclid(7)) as usize] += 1;
        if let Some((pc, pa)) = prev {
            if pc == conv && (0..=CHAT_GAP_MS).contains(&(at - pa)) {
                s.chat_seconds += (at - pa) / 1000;
            }
        }
        prev = Some((conv, *at));
        s.first_at = Some(s.first_at.map_or(*at, |f| f.min(*at)));
        s.last_at = Some(s.last_at.map_or(*at, |l| l.max(*at)));
    }
    s
}

/// 대화 목록 검색 `mes:글`에 걸린 메시지 하나 (`snippet`: 걸린 곳 앞뒤 조금)
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MessageHit {
    pub conversation_id: String,
    pub message_id: String,
    pub snippet: String,
}

/// 한 번에 돌려줄 걸린 메시지 수 상한 (대화 목록 옆에 보일 만큼)
const MESSAGE_HIT_LIMIT: i64 = 500;

/// 글이 든 메시지 (대문자·소문자 무시). 대화별로 오래된 것부터
pub async fn messages_with_text<'e, E>(executor: E, character_id: Option<&str>, text: &str) -> Result<Vec<MessageHit>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT m.conversation_id, m.id, m.content FROM messages m JOIN conversations c ON c.id = m.conversation_id
         WHERE instr(lower(m.content), lower(?1)) > 0 AND (?2 IS NULL OR c.character_id = ?2)
         ORDER BY m.conversation_id, m.seq LIMIT ?3",
    )
    .bind(text)
    .bind(character_id)
    .bind(MESSAGE_HIT_LIMIT)
    .fetch_all(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(conversation_id, message_id, content)| MessageHit {
            conversation_id,
            message_id,
            snippet: snippet(&content, text),
        })
        .collect())
}

/// 걸린 곳 앞 20자·뒤 40자 (줄바꿈은 빈칸으로, 잘린 쪽에 …)
fn snippet(content: &str, text: &str) -> String {
    let chars: Vec<char> = content.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    let lower: Vec<char> = chars.iter().flat_map(|c| c.to_lowercase()).collect();
    let needle: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    // 소문자로 바꿔도 글자 수가 같을 때만 자리를 맞춘다 (아니면 앞에서부터)
    let at = if lower.len() == chars.len() && !needle.is_empty() {
        lower.windows(needle.len()).position(|w| w == needle.as_slice()).unwrap_or(0)
    } else {
        0
    };
    let start = at.saturating_sub(20);
    let end = (at + needle.len() + 40).min(chars.len());
    let body: String = chars[start..end].iter().collect();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        body.trim(),
        if end < chars.len() { "…" } else { "" }
    )
}

/// 읽기 모드 (5-E-6)
pub async fn set_read_mode<'e, E>(executor: E, id: &str, on: bool) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE conversations SET read_mode = ? WHERE id = ?")
        .bind(on)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

pub async fn move_to_folder<'e, E>(executor: E, id: &str, folder_id: Option<&str>) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE conversations SET folder_id = ? WHERE id = ?")
        .bind(folder_id)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

pub async fn set_options<'e, E>(executor: E, id: &str, o: &ConversationOptions) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    // API와 모델은 독립적으로 저장한다 (모델은 추론 강도와 함께 잠금·해제)
    let r = sqlx::query(
        "UPDATE conversations SET persona_id = ?, prompt_preset_id = ?, model = ?, api_profile_id = ?
         WHERE id = ?",
    )
    // 빈 페르소나 = 자물쇠 풂 → 캐릭터 기본 → 전역 (ADR-028). FK라 빈 글이 아니라 NULL로
    .bind(Some(o.persona_id.as_str()).filter(|s| !s.is_empty()))
    .bind(&o.prompt_preset_id)
    .bind(o.model.as_deref().map(str::trim).filter(|m| !m.is_empty()))
    .bind(&o.api_profile_id)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(r.rows_affected() != 0)
}

/// 대화를 새 대화로 복사. `upto`가 있으면 그 메시지(포함)까지만 — 분기 나누기.
/// 메시지 시각은 그대로 둔다 (기록 정렬이 created_at 기준).
pub async fn copy_conversation(pool: &SqlitePool, id: &str, title: &str, upto: Option<&str>) -> Result<String, Error> {
    copy_room(pool, id, title, upto, false).await
}

pub async fn copy_room(pool: &SqlitePool, id: &str, title: &str, upto: Option<&str>, standalone: bool) -> Result<String, Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let new_id = Uuid::new_v4().to_string();
    let t = now();
    sqlx::query(
        "INSERT INTO conversations (id,title,character_id,persona_id,prompt_preset_id,world_info_ids,mode,meta,pinned,images_enabled,folder_id,api_profile_id,model,created_at,updated_at,host_conversation_id)
         SELECT ?,?,character_id,persona_id,prompt_preset_id,world_info_ids,CASE WHEN ? THEN 'chat' ELSE mode END,
         CASE WHEN ? THEN json_remove(COALESCE(meta,'{}'),'$.phone','$.phoneCalls','$.pendingReply','$.branch','$.callerOrigin') ELSE meta END,
         0,images_enabled,folder_id,api_profile_id,model,?,?,CASE WHEN ? THEN NULL ELSE host_conversation_id END FROM conversations WHERE id = ?",
    )
    .bind(&new_id)
    .bind(title)
    .bind(standalone)
    .bind(standalone)
    .bind(t)
    .bind(t)
    .bind(standalone)
    .bind(id)
    .execute(&mut *tx)
    .await?;

    let rows = sqlx::query_as::<_, MessageRow>("SELECT * FROM messages WHERE conversation_id = ? ORDER BY created_at, rowid")
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
    if let Some(stop) = upto {
        if !rows.iter().any(|r| r.id == stop) {
            return Err(Error::RowNotFound);
        }
    }
    for mut r in rows {
        if standalone {
            if let Some(mut m) = r.meta.as_deref().and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok()) {
                if crate::service::chat::phone_life::pending_delivery(Some(&m), t) || m.pointer("/info/callInvite").and_then(|v| v.as_bool()) == Some(true) {
                    continue;
                }
                if let Some(info) = m.get_mut("info").and_then(|v| v.as_object_mut()) {
                    info.remove("proactive");
                    info.remove("routeRevision");
                }
                r.meta = Some(m.to_string());
            }
        }
        let last = upto == Some(r.id.as_str());
        sqlx::query(
            "INSERT INTO messages (id,conversation_id,seq,role,name,content,character_id,meta,created_at,updated_at)
             VALUES (?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&new_id)
        .bind(r.seq)
        .bind(&r.role)
        .bind(&r.name)
        .bind(&r.content)
        .bind(&r.character_id)
        .bind(&r.meta)
        .bind(r.created_at)
        .bind(r.updated_at)
        .execute(&mut *tx)
        .await?;
        if last {
            break;
        }
    }
    tx.commit().await?;
    Ok(new_id)
}

// ---------- 메시지 ----------
pub async fn get_message<'e, E>(executor: E, id: &str) -> Result<Message, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, MessageRow>("SELECT * FROM messages WHERE id = ?")
        .bind(id)
        .fetch_one(executor)
        .await?;
    Ok(row.into())
}

pub async fn last_message<'e, E>(executor: E, conversation_id: &str) -> Result<Option<Message>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, MessageRow>("SELECT * FROM messages WHERE conversation_id = ? ORDER BY created_at DESC, rowid DESC LIMIT 1")
        .bind(conversation_id)
        .fetch_optional(executor)
        .await?;
    Ok(row.map(Into::into))
}

/// 다음 메시지 번호 (대화 안에서 seq는 겹치면 안 됨)
pub async fn next_seq<'e, E>(executor: E, conversation_id: &str) -> Result<i64, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query_scalar("SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE conversation_id = ?")
        .bind(conversation_id)
        .fetch_one(executor)
        .await
}

/// 새 메시지 저장 (seq는 알아서). 저장된 메시지를 돌려준다.
pub async fn push_message(pool: &SqlitePool, input: MessageInput) -> Result<Message, Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let msg = push_message_in(&mut tx, input).await?;
    tx.commit().await?;
    Ok(msg)
}

/// Share the caller's transaction when a single reply also writes a scene or a phone message.
pub(crate) async fn push_message_in(db: &mut sqlx::SqliteConnection, mut input: MessageInput) -> Result<Message, Error> {
    input.seq = next_seq(&mut *db, &input.conversation_id).await?;
    let msg = super::conversation::append_message(&mut *db, input).await?;
    super::conversation::touch_conversation(db, &msg.conversation_id).await?;
    Ok(msg)
}

pub async fn save_prompt<'e, E>(executor: E, message_id: &str, prompt: &serde_json::Value) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query("INSERT INTO message_prompts (message_id, prompt, created_at) VALUES (?,?,?) ON CONFLICT(message_id) DO UPDATE SET prompt = excluded.prompt, created_at = excluded.created_at")
        .bind(message_id)
        .bind(prompt.to_string())
        .bind(now())
        .execute(executor)
        .await?;
    Ok(())
}

pub async fn get_prompt<'e, E>(executor: E, message_id: &str) -> Result<Option<serde_json::Value>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let s: Option<String> = sqlx::query_scalar("SELECT prompt FROM message_prompts WHERE message_id = ?")
        .bind(message_id)
        .fetch_optional(executor)
        .await?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

// ---------- 대화 meta ----------
/// 대화 meta에 키를 합친다 (JSON merge patch: 값이 null이면 그 키를 지움)
pub async fn patch_conversation_meta(pool: &SqlitePool, id: &str, patch: &serde_json::Value) -> Result<(), Error> {
    sqlx::query("UPDATE conversations SET meta = json_patch(COALESCE(meta, '{}'), ?), updated_at = ? WHERE id = ?")
        .bind(patch.to_string())
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod search_tests {
    #[test]
    fn stats_count_weekdays_and_close_gaps_only() {
        let min = 60_000;
        // 2026-11-22 (일요일) 00:30 한국 시각 = 2026-11-21 15:30 UTC
        let sun_kst = 1_795_282_200_000_i64;
        let rows = vec![
            ("a".to_string(), sun_kst),
            ("a".to_string(), sun_kst + 10 * min),
            ("a".to_string(), sun_kst + 2 * 60 * min),       // 1시간 50분 뒤 → 끊김
            ("b".to_string(), sun_kst + 2 * 60 * min + min), // 다른 대화 → 이어지지 않음
        ];
        let s = super::stats_from(2, &rows, 540);
        assert_eq!(s.messages, 4);
        assert_eq!(s.chat_seconds, 600);
        assert_eq!(s.weekdays[0], 4, "한국 시각으로는 모두 일요일: {:?}", s.weekdays);
        assert_eq!(super::stats_from(2, &rows, 0).weekdays[6], 4, "UTC로는 토요일");
        assert_eq!(s.first_at, Some(sun_kst));
    }

    #[tokio::test]
    async fn finds_messages_that_contain_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::conn::init_pool(dir.path().to_path_buf()).await.unwrap();
        for sql in [
            "INSERT INTO characters (id, name, created_at, updated_at) VALUES ('a', 'A', 1, 1), ('b', 'B', 1, 1)",
            "INSERT INTO conversations (id, title, character_id, created_at, updated_at) VALUES ('c1', 't', 'a', 1, 1), ('c2', 't', 'a', 1, 1), ('c3', 't', 'b', 1, 1)",
            "INSERT INTO messages (id, conversation_id, seq, role, content, created_at, updated_at) VALUES
             ('m1', 'c1', 1, 'user', '숲에서 Wolf를 봤다', 1, 1), ('m2', 'c1', 2, 'assistant', '늑대(wolf)다', 2, 2),
             ('m3', 'c2', 1, 'user', '안녕', 1, 1), ('m4', 'c3', 1, 'user', 'wolf', 1, 1)",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&db).await.unwrap();
        }
        let hits = super::messages_with_text(&db, Some("a"), "WOLF").await.unwrap();
        let ids: Vec<_> = hits.iter().map(|h| (h.conversation_id.as_str(), h.message_id.as_str())).collect();
        assert_eq!(ids, vec![("c1", "m1"), ("c1", "m2")]);
        assert_eq!(hits[0].snippet, "숲에서 Wolf를 봤다");
        assert_eq!(super::messages_with_text(&db, None, "wolf").await.unwrap().len(), 3);
        assert!(super::messages_with_text(&db, Some("a"), "없는 말").await.unwrap().is_empty());
    }

    #[test]
    fn snippet_keeps_a_window_around_the_match() {
        let long = format!("{}늑대가 나타났다{}", "가".repeat(30), "나".repeat(60));
        let s = super::snippet(&long, "늑대");
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(s.contains("늑대가 나타났다"), "{s}");
        assert_eq!(super::snippet("줄\nbreak wolf", "WOLF"), "줄 break wolf");
    }
}
