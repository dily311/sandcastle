//! 다인봇 출연진 (M46): 캐릭터 또는 대화방이 갖는 등장인물과 그 감정 그림
use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(FromRow, Debug, Clone)]
pub struct CastMemberRow {
    pub id: String,
    pub character_id: Option<String>,
    pub conversation_id: Option<String>,
    pub name: String,
    pub description: String,
    pub avatar: Option<String>,
    pub avatar_fit: Option<String>,
    pub color: Option<String>,
    pub status: String,
    pub always_active: i64,
    /// JSON 배열
    pub keys: String,
    pub enabled: i64,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 프런트 전달용 출연진
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    pub id: String,
    /// 캐릭터 출연진이면 그 캐릭터
    pub character_id: Option<String>,
    /// 대화방 출연진이면 그 대화방
    pub conversation_id: Option<String>,
    pub name: String,
    pub description: String,
    pub avatar: Option<String>,
    pub avatar_fit: Option<String>,
    pub color: Option<String>,
    pub status: String,
    /// 설명을 늘 보냄 (아니면 키워드가 나올 때만)
    pub always_active: bool,
    pub keys: Vec<String>,
    pub enabled: bool,
    pub sort_order: i64,
    pub updated_at: i64,
}

impl From<CastMemberRow> for CastMember {
    fn from(r: CastMemberRow) -> Self {
        Self {
            keys: serde_json::from_str(&r.keys).unwrap_or_default(),
            always_active: r.always_active != 0,
            enabled: r.enabled != 0,
            id: r.id,
            character_id: r.character_id,
            conversation_id: r.conversation_id,
            name: r.name,
            description: r.description,
            avatar: r.avatar,
            avatar_fit: r.avatar_fit,
            color: r.color,
            status: r.status,
            sort_order: r.sort_order,
            updated_at: r.updated_at,
        }
    }
}

/// 출연진 만들기(id 없음)·고치기. 주인은 character_id·conversation_id 중 하나
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMemberInput {
    pub id: Option<String>,
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub conversation_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub avatar_fit: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub always_active: bool,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// 대화방에서 보이는 출연진: 어디서 왔는지와 대화방에서 끈 것인지
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RoomCastMember {
    #[serde(flatten)]
    pub member: CastMember,
    /// 캐릭터 출연진인데 이 대화방에서 끔
    pub off_here: bool,
    pub images: Vec<CastMemberImage>,
}

/// 대화방의 다인봇 상태
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RoomCast {
    /// 캐릭터의 다인봇 스위치
    pub character_enabled: bool,
    /// 대화방 덮어쓰기 (없으면 캐릭터를 따름)
    pub conversation_enabled: Option<bool>,
    /// 실제로 다인봇 지시를 보내는지
    pub enabled: bool,
    /// 캐릭터 출연진 다음 대화방 출연진
    pub members: Vec<RoomCastMember>,
}

#[derive(FromRow, Debug, Clone)]
pub struct CastMemberImageRow {
    pub id: String,
    pub cast_member_id: String,
    /// 감정 이름 (빈 글 = 기본 그림)
    pub emotion: String,
    pub file_path: String,
    pub thumb_path: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 프런트 전달용. 경로는 절대 경로
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMemberImage {
    pub id: String,
    pub cast_member_id: String,
    pub emotion: String,
    pub path: String,
    pub thumbnail_path: Option<String>,
    pub sort_order: i64,
    pub updated_at: i64,
}

impl CastMemberImage {
    pub fn from_row(r: CastMemberImageRow, app_data_dir: &Path) -> Self {
        let abs = |p: &str| app_data_dir.join(p).to_string_lossy().to_string();
        Self {
            path: abs(&r.file_path),
            thumbnail_path: r.thumb_path.as_deref().map(abs),
            id: r.id,
            cast_member_id: r.cast_member_id,
            emotion: r.emotion,
            sort_order: r.sort_order,
            updated_at: r.updated_at,
        }
    }
}

/// 출연진으로 가져올 수 있는 로어북 항목 (M46)
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastCandidate {
    pub id: String,
    pub book_id: String,
    pub book_name: String,
    /// 출연진이 될 이름 (제목 → 첫 키워드)
    pub name: String,
    pub category: String,
    pub keys: Vec<String>,
    pub content: String,
    pub constant: bool,
    pub enabled: bool,
}
