use crate::models::game::*;
use sqlx::{Error, Executor, Sqlite, Transaction};
use uuid::Uuid;

// ---------------------------------------------------------
// 게임 대화 세션
// ---------------------------------------------------------
pub async fn get_all_game_conversations<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameConversations>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_as::<_, GameConversationsRow>(
        r#"
        SELECT
            id,
            game_id,
            session_id,
            branch_key,
            participants_key,
            title,
            created_at,
            updated_at
        FROM game_conversations
        WHERE game_id = ?
        "#,
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn get_game_conversation_conversation_id<'e, E>(
    executor: E,
    game_id: &str,
    session_id: &str,
    participants_key: &str,
    branch_key: &str,
) -> Result<Option<String>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let rows = sqlx::query_scalar::<_, String>(
        r#"
        SELECT id FROM game_conversations WHERE game_id = ? AND session_id = ? AND participants_key = ? AND branch_key = ?
        "#,
    )
    .bind(game_id)
    .bind(session_id)
    .bind(participants_key)
    .bind(branch_key)
    .fetch_optional(executor)
    .await?;
    Ok(rows)
}
pub async fn forked_game_conversations(tx: &mut Transaction<'_, Sqlite>, session_id: &str, new_session_id: &str) -> Result<Vec<(String, String)>, Error> {
    // 기존 데이터의 id와 기타 필요한 정보 조회
    let old_records: Vec<String> = sqlx::query_scalar("SELECT id FROM game_conversations WHERE session_id = ?")
        .bind(session_id)
        .fetch_all(&mut **tx)
        .await?;

    // 각 행마다 대응될 새로운 id(문자열)들을 미리 생성
    let mut paired_ids = Vec::with_capacity(old_records.len());
    let mut old_ids = Vec::new();
    let mut new_ids = Vec::new();

    for record in old_records {
        let old_id = record;
        let new_id = Uuid::new_v4().to_string(); // 새로운 문자열 ID 생성 (예: UUID)

        old_ids.push(old_id.clone());
        new_ids.push(new_id.clone());
        paired_ids.push((old_id, new_id));
    }

    // INSERT 쿼리 실행
    for (old_id, new_id) in paired_ids.clone() {
        let _result = sqlx::query(
            "
            INSERT INTO game_conversations (
                id, game_id, session_id, branch_key, participants_key, title, created_at, updated_at 
            )
            SELECT 
                ?,game_id, ?, branch_key, participants_key, title, created_at, updated_at 
            FROM game_conversations 
            WHERE id = ?
            ",
        )
        .bind(&new_id)
        .bind(new_session_id)
        .bind(&old_id)
        .execute(&mut **tx)
        .await?;
    }

    Ok(paired_ids)
}

pub async fn upsert_game_conversation<'e, E>(executor: E, input: GameConversationsInput) -> Result<String, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_conversations (
            id,
            game_id,
            session_id,
            branch_key,
            participants_key,
            title,
            created_at,
            updated_at
        )
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            title = excluded.title,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(&input.game_id)
    .bind(&input.session_id)
    .bind(&input.branch_key)
    .bind(&input.participants_key)
    .bind(&input.title)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(id)
}

// ------ messages ---------
/// 한 플레이(세션)의 모든 대화 메시지, 시간 순 (jsonl 내보내기, 5-E-20-3)
pub async fn get_session_game_messages<'e, E>(executor: E, session_id: &str) -> Result<Vec<GameMessages>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMessagesRow>(
        "SELECT m.id, m.seq, m.conversation_id, m.role, m.name, m.content, m.character_id, m.meta, m.created_at, m.updated_at
    FROM game_messages m
    INNER JOIN game_conversations c ON m.conversation_id = c.id
    WHERE c.session_id = ?
    ORDER BY m.created_at, m.rowid",
    )
    .bind(session_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_all_game_messages<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameMessages>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMessagesRow>(
        "SELECT m.id, m.seq, m.conversation_id, m.role, m.name, m.content, m.character_id, m.meta, m.created_at, m.updated_at
    FROM game_messages m
    INNER JOIN game_conversations c ON m.conversation_id = c.id 
    WHERE c.game_id = ?
    ORDER BY created_at, rowid",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_messages_lookup<'e, E>(executor: E, conversation_id: &str, from_seq: Option<u32>, to_seq: u32) -> Result<Vec<GameMessages>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMessagesRow>(
        "SELECT 
        id, seq, conversation_id, role, name, content, character_id, meta, created_at, updated_at  FROM game_messages 
    WHERE conversation_id = ? 
        AND seq BETWEEN ? and ?
    ORDER BY created_at, rowid",
    )
    .bind(conversation_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_game_messages<'e, E>(executor: E, conversation_id: &str) -> Result<Vec<GameMessages>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameMessagesRow>(
    "SELECT id, seq, conversation_id, role, name, content, character_id, meta, created_at, updated_at  FROM game_messages WHERE conversation_id = ? ORDER BY created_at, rowid"
    )
    .bind(conversation_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().map(Into::into).collect())
}
pub async fn get_message_meta<'e, E>(executor: E, id: &str) -> Result<Option<serde_json::Value>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_scalar::<_, String>("SELECT meta FROM game_messages WHERE id = ?")
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}
pub async fn forked_game_messages(
    tx: &mut Transaction<'_, Sqlite>,
    conversation_id: &str,
    new_conversation_id: &str,
    from_seq: Option<u32>,
    to_seq: u32,
) -> Result<Vec<(String, String)>, Error> {
    // 기존 데이터의 id와 기타 필요한 정보 조회
    let old_records: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM game_messages 
        WHERE conversation_id = ? 
            AND seq BETWEEN ? and ?
        ORDER BY created_at, rowid
        ",
    )
    .bind(conversation_id)
    .bind(from_seq.unwrap_or(0))
    .bind(to_seq)
    .fetch_all(&mut **tx)
    .await?;

    // 각 행마다 대응될 새로운 id(문자열)들을 미리 생성
    let mut paired_ids = Vec::with_capacity(old_records.len());
    let mut old_ids = Vec::new();
    let mut new_ids = Vec::new();

    for record in old_records {
        let old_id = record;
        let new_id = Uuid::new_v4().to_string(); // 새로운 문자열 ID 생성 (예: UUID)

        old_ids.push(old_id.clone());
        new_ids.push(new_id.clone());
        paired_ids.push((old_id, new_id));
    }

    // INSERT 쿼리 실행
    for (old_id, new_id) in paired_ids.clone() {
        let _result = sqlx::query(
            "
        INSERT INTO game_messages (
            id, seq, conversation_id, role, name, content, character_id, meta, created_at, updated_at
        )
        SELECT 
            ?, seq, ?, role, name, content, character_id, meta, created_at, updated_at  FROM game_messages 
        WHERE id=?
        ",
        )
        .bind(&new_id)
        .bind(new_conversation_id)
        .bind(&old_id)
        .execute(&mut **tx)
        .await?;
    }

    Ok(paired_ids)
}
pub async fn upsert_game_message<'e, E>(executor: E, conversation_id: &str, input: GameMessagesInput) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let id = input.id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    let meta = serde_json::to_string(&input.meta).unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();
    sqlx::query(
        r#"
        INSERT INTO game_messages ( id, seq, conversation_id, role, name, content, character_id, meta, created_at, updated_at ) 
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
            seq=excluded.seq, 
            conversation_id=excluded.conversation_id, 
            role=excluded.role, 
            name=excluded.name, 
            content=excluded.content, 
            character_id=excluded.character_id, 
            meta=excluded.meta, 
            updated_at=excluded.updated_at
        "#,
    )
    .bind(&id)
    .bind(input.seq)
    .bind(conversation_id)
    .bind(&input.role)
    .bind(&input.name)
    .bind(&input.content)
    .bind(&input.character_id)
    .bind(meta)
    .bind(now)
    .bind(now)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn update_game_message_meta<'e, E>(executor: E, id: &str, meta: serde_json::Value) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let meta_string = serde_json::to_string(&meta).unwrap_or_default();
    let result = sqlx::query("UPDATE game_messages SET meta = ? WHERE id = ?")
        .bind(meta_string)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() != 0)
}
pub async fn delete_game_message<'e, E>(executor: E, id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query("DELETE FROM game_messages WHERE id = ?").bind(id).execute(executor).await?;
    Ok(result.rows_affected() != 0)
}

// ---------참여자---------
pub async fn get_all_game_conversations_participants<'e, E>(executor: E, game_id: &str) -> Result<Vec<GameConversationParticipants>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameConversationParticipants>(
        "SELECT p.conversation_id, p.game_character_id, p.sort_order
    FROM game_conversation_participants p
    INNER JOIN game_conversation c ON p.conversation_id = c.id 
    WHERE c.game_id = ?",
    )
    .bind(game_id)
    .fetch_all(executor)
    .await?;
    Ok(result.into_iter().collect())
}
pub async fn get_game_conversations_participant<'e, E>(executor: E, conversation_id: &str) -> Result<GameConversationParticipants, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let result = sqlx::query_as::<_, GameConversationParticipants>(
        "SELECT conversation_id, game_character_id, sort_order FROM game_conversation_participants WHERE conversation_id = ?",
    )
    .bind(conversation_id)
    .fetch_one(executor)
    .await?;
    Ok(result)
}
pub async fn forked_game_conversations_participant<'e, E>(executor: E, conversation_id: &str, new_conversation_id: &str) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "
    INSERT INTO game_conversation_participants (
        conversation_id, game_character_id, sort_order
    )
    SELECT 
        ?, game_character_id, sort_order 
    FROM game_conversation_participants 
    WHERE conversation_id = ?",
    )
    .bind(new_conversation_id)
    .bind(conversation_id)
    .execute(executor)
    .await?;
    Ok(())
}
pub async fn upsert_game_conversations_participant<'e, E>(executor: E, conversation_id: &str, game_character_id: &str, sort_order: i64) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        r#"
        INSERT INTO game_conversation_participants ( conversation_id, game_character_id, sort_order ) 
        VALUES (?, ?, ?)
        ON CONFLICT(conversation_id, game_character_id) DO UPDATE SET
            sort_order=excluded.sort_order 
        "#,
    )
    .bind(conversation_id)
    .bind(game_character_id)
    .bind(sort_order)
    .execute(executor)
    .await?;
    Ok(())
}

// =======================================
// 세션별 AI 설정
// =======================================

/// (api_profile_id, prompt_preset_id). 없으면 둘 다 None
pub async fn get_game_session_options<'e, E>(executor: E, session_id: &str) -> Result<(Option<String>, Option<String>), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_as::<_, (Option<String>, Option<String>)>("SELECT api_profile_id, prompt_preset_id FROM game_session_options WHERE session_id = ?")
        .bind(session_id)
        .fetch_optional(executor)
        .await?;
    Ok(row.unwrap_or((None, None)))
}

/// 이 플레이의 모델 (NULL = API의 기본 모델, ADR-020)
pub async fn get_game_session_model<'e, E>(executor: E, session_id: &str) -> Result<Option<String>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_scalar::<_, Option<String>>("SELECT model FROM game_session_options WHERE session_id = ?")
        .bind(session_id)
        .fetch_optional(executor)
        .await?;
    Ok(row.flatten())
}

/// 플레이의 API·프리셋·모델 저장. 모델은 API에 딸린 이름이라 API가 (정해진 것에서) 다른 것으로 바뀌면 NULL로 돌아간다
pub async fn set_game_session_options<'e, E>(
    executor: E,
    session_id: &str,
    api_profile_id: Option<&str>,
    prompt_preset_id: Option<&str>,
    model: Option<&str>,
) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let api = api_profile_id.filter(|s| !s.is_empty());
    sqlx::query(
        "INSERT INTO game_session_options (session_id, api_profile_id, prompt_preset_id, model, updated_at) VALUES (?,?,?,?,?)
         ON CONFLICT(session_id) DO UPDATE SET
           model = CASE WHEN game_session_options.api_profile_id IS excluded.api_profile_id OR game_session_options.api_profile_id IS NULL THEN excluded.model ELSE NULL END,
           api_profile_id = excluded.api_profile_id, prompt_preset_id = excluded.prompt_preset_id, updated_at = excluded.updated_at",
    )
    .bind(session_id)
    .bind(api)
    .bind(prompt_preset_id.filter(|s| !s.is_empty()))
    .bind(model.map(str::trim).filter(|m| !m.is_empty()))
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(executor)
    .await?;
    Ok(())
}

/// 이 플레이의 화면 id (NULL = 템플릿의 기본 화면, 4-B-3)
pub async fn get_game_session_screen<'e, E>(executor: E, session_id: &str) -> Result<Option<String>, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let row = sqlx::query_scalar::<_, Option<String>>("SELECT screen FROM game_session_options WHERE session_id = ?")
        .bind(session_id)
        .fetch_optional(executor)
        .await?;
    Ok(row.flatten())
}

/// 이 플레이의 화면 저장. 다른 설정(API·프리셋·모델)은 그대로. 빈 값 = 템플릿의 기본 화면
pub async fn set_game_session_screen<'e, E>(executor: E, session_id: &str, screen: Option<&str>) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT INTO game_session_options (session_id, screen, updated_at) VALUES (?,?,?)
         ON CONFLICT(session_id) DO UPDATE SET screen = excluded.screen, updated_at = excluded.updated_at",
    )
    .bind(session_id)
    .bind(screen.map(str::trim).filter(|s| !s.is_empty()))
    .bind(chrono::Utc::now().timestamp_millis())
    .execute(executor)
    .await?;
    Ok(())
}

/// 분기: 부모 세션의 AI 설정을 새 세션으로
pub async fn forked_game_session_options<'e, E>(executor: E, parent_session_id: &str, new_session_id: &str) -> Result<(), Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    sqlx::query(
        "INSERT OR IGNORE INTO game_session_options (session_id, api_profile_id, prompt_preset_id, model, screen, updated_at)
         SELECT ?, api_profile_id, prompt_preset_id, model, screen, updated_at FROM game_session_options WHERE session_id = ?",
    )
    .bind(new_session_id)
    .bind(parent_session_id)
    .execute(executor)
    .await?;
    Ok(())
}

/// 세션의 플레이어 페르소나 바꾸기
pub async fn set_game_session_player<'e, E>(executor: E, session_id: &str, player_id: &str) -> Result<bool, Error>
where
    E: Executor<'e, Database = Sqlite>,
{
    let r = sqlx::query("UPDATE game_player_sessions SET player_id = ? WHERE id = ?")
        .bind(player_id)
        .bind(session_id)
        .execute(executor)
        .await?;
    Ok(r.rows_affected() != 0)
}

#[cfg(test)]
mod session_options_tests {
    use super::*;

    #[tokio::test]
    async fn options_save_and_follow_a_fork() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("src/db/migrations").run(&pool).await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF").execute(&pool).await.unwrap();
        for id in ["s1", "s2"] {
            sqlx::query("INSERT INTO game_player_sessions (id, game_id, player_id, head_seq) VALUES (?, 'g', 'default', 0)")
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }

        assert_eq!(get_game_session_options(&pool, "s1").await.unwrap(), (None, None), "없으면 앱 기본값");
        set_game_session_options(&pool, "s1", Some("api1"), Some(""), None).await.unwrap();
        assert_eq!(
            get_game_session_options(&pool, "s1").await.unwrap(),
            (Some("api1".into()), None),
            "빈 값은 기본값으로"
        );
        assert_eq!(
            get_game_session_model(&pool, "s1").await.unwrap(),
            None,
            "모델은 따로 고르기 전엔 API의 기본 모델"
        );

        // 모델 (ADR-020): 같은 API에서 고르면 저장, API가 다른 것으로 바뀌면 초기화, 앱 기본 API를 따라가던 플레이는 API와 한꺼번에 정해도 유지
        set_game_session_options(&pool, "s1", Some("api1"), None, Some(" m1 ")).await.unwrap();
        assert_eq!(get_game_session_model(&pool, "s1").await.unwrap().as_deref(), Some("m1"));
        forked_game_session_options(&pool, "s1", "s2").await.unwrap();
        assert_eq!(get_game_session_options(&pool, "s2").await.unwrap(), (Some("api1".into()), None));
        assert_eq!(
            get_game_session_model(&pool, "s2").await.unwrap().as_deref(),
            Some("m1"),
            "분기는 모델도 가져감"
        );

        // 화면 (4-B-3): 다른 설정을 건드리지 않고, 분기가 가져감
        assert_eq!(get_game_session_screen(&pool, "s1").await.unwrap(), None, "없으면 템플릿의 기본 화면");
        set_game_session_screen(&pool, "s1", Some("chat")).await.unwrap();
        assert_eq!(get_game_session_screen(&pool, "s1").await.unwrap().as_deref(), Some("chat"));
        assert_eq!(get_game_session_model(&pool, "s1").await.unwrap().as_deref(), Some("m1"), "화면만 바뀜");
        sqlx::query("INSERT INTO game_player_sessions (id, game_id, player_id, head_seq) VALUES ('s3', 'g', 'default', 0)")
            .execute(&pool)
            .await
            .unwrap();
        forked_game_session_options(&pool, "s1", "s3").await.unwrap();
        assert_eq!(
            get_game_session_screen(&pool, "s3").await.unwrap().as_deref(),
            Some("chat"),
            "분기는 화면도 가져감"
        );
        set_game_session_screen(&pool, "s1", Some(" ")).await.unwrap();
        assert_eq!(get_game_session_screen(&pool, "s1").await.unwrap(), None, "빈 값은 기본 화면으로");
        set_game_session_options(&pool, "s1", Some("api2"), None, Some("m1")).await.unwrap();
        assert_eq!(get_game_session_model(&pool, "s1").await.unwrap(), None, "API를 바꾸면 모델은 초기화");
        set_game_session_options(&pool, "s3", None, None, None).await.unwrap();
        set_game_session_options(&pool, "s3", Some("api1"), None, Some("m2")).await.unwrap();
        assert_eq!(get_game_session_model(&pool, "s3").await.unwrap().as_deref(), Some("m2"));

        assert!(set_game_session_player(&pool, "s2", "min").await.unwrap());
        let player: String = sqlx::query_scalar("SELECT player_id FROM game_player_sessions WHERE id = 's2'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(player, "min");
    }
}
