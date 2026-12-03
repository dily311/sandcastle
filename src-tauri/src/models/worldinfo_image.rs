//! 다인봇 등장인물 그림 (5-F-2-2, ADR-023 추가): 로어북 '캐릭터' 항목의 감정 이름별 그림
use std::path::Path;

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(FromRow, Debug, Clone)]
pub struct WorldinfoEntryImageRow {
    pub id: String,
    pub entry_id: String,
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
pub struct WorldinfoEntryImage {
    pub id: String,
    pub entry_id: String,
    pub emotion: String,
    pub path: String,
    pub thumbnail_path: Option<String>,
    pub sort_order: i64,
    pub updated_at: i64,
}

impl WorldinfoEntryImage {
    pub fn from_row(r: WorldinfoEntryImageRow, app_data_dir: &Path) -> Self {
        let abs = |p: &str| app_data_dir.join(p).to_string_lossy().to_string();
        Self {
            path: abs(&r.file_path),
            thumbnail_path: r.thumb_path.as_deref().map(abs),
            id: r.id,
            entry_id: r.entry_id,
            emotion: r.emotion,
            sort_order: r.sort_order,
            updated_at: r.updated_at,
        }
    }
}

/// 감정 이름 바꾸기
#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldinfoEntryImageInput {
    pub emotion: String,
}
