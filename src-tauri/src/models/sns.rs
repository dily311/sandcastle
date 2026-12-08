//! 폰 SNS 앱 (5-M-2, ADR-040): 게시물·댓글
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// 앱 이름 (같은 저장소를 쓰고 앱별 슬롯·스킨으로 나눈다)
pub const APPS: &[&str] = &["instagram", "x", "threadic"];
/// 올린 사람 종류: 캐릭터·페르소나, 또는 AI가 만든 곁다리 계정
pub const AUTHOR_KINDS: &[&str] = &["character", "persona", "extra", "custom"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsComment {
    pub id: String,
    pub post_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub text: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(FromRow)]
pub struct SnsCommentRow {
    pub id: String,
    pub post_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub text: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<SnsCommentRow> for SnsComment {
    fn from(r: SnsCommentRow) -> Self {
        Self {
            id: r.id,
            post_id: r.post_id,
            author_kind: r.author_kind,
            author_id: r.author_id,
            author_name: r.author_name,
            text: r.text,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsCommentInput {
    /// 없으면 새로 만든다
    pub id: Option<String>,
    pub post_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub text: String,
    /// 없으면 지금
    pub created_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsPost {
    pub id: String,
    pub app: String,
    pub owner_kind: String,
    pub owner_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub handle: String,
    pub caption: String,
    /// 그림 설명 (그림이 없으면 글 카드)
    pub image_prompt: String,
    pub image_path: Option<String>,
    pub location: String,
    pub likes: i64,
    pub liked: bool,
    pub meta: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
    /// 대화방 폰 피드면 그 대화방 (전역 폰 피드는 None)
    pub host_conversation_id: Option<String>,
    /// 오래된 것부터
    pub comments: Vec<SnsComment>,
}

#[derive(FromRow)]
pub struct SnsPostRow {
    pub id: String,
    pub app: String,
    pub owner_kind: String,
    pub owner_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub handle: String,
    pub caption: String,
    pub image_prompt: String,
    pub image_path: Option<String>,
    pub location: String,
    pub likes: i64,
    pub liked: bool,
    pub meta: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    #[sqlx(default)]
    pub host_conversation_id: Option<String>,
}

impl From<SnsPostRow> for SnsPost {
    fn from(r: SnsPostRow) -> Self {
        Self {
            id: r.id,
            app: r.app,
            owner_kind: r.owner_kind,
            owner_id: r.owner_id,
            author_kind: r.author_kind,
            author_id: r.author_id,
            author_name: r.author_name,
            handle: r.handle,
            caption: r.caption,
            image_prompt: r.image_prompt,
            image_path: r.image_path,
            location: r.location,
            likes: r.likes,
            liked: r.liked,
            meta: r.meta.and_then(|m| serde_json::from_str(&m).ok()),
            created_at: r.created_at,
            updated_at: r.updated_at,
            host_conversation_id: r.host_conversation_id,
            comments: vec![],
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsPostInput {
    /// 없으면 새로 만든다
    pub id: Option<String>,
    pub app: String,
    pub owner_kind: String,
    pub owner_id: String,
    pub author_kind: String,
    pub author_id: Option<String>,
    pub author_name: String,
    pub handle: String,
    pub caption: String,
    pub image_prompt: String,
    pub image_path: Option<String>,
    pub location: String,
    pub likes: i64,
    pub liked: bool,
    pub meta: Option<serde_json::Value>,
    /// 없으면 지금 (고칠 때는 원래 시각을 둔다)
    pub created_at: Option<i64>,
    /// 대화방 폰 피드면 그 대화방 (전역 폰은 비움). 고칠 때는 바뀌지 않는다
    #[serde(default)]
    pub host_conversation_id: Option<String>,
}
