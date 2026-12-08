//! 폰 데이터 내보내기·불러오기·초기화 (M48-11). 파일 하나(JSON)로 옮긴다.
//!
//! - SNS 피드 하나: 그 앱·피드의 게시물·댓글·반응. 그림은 파일 내용을 같이 넣는다(base64).
//! - 전역 폰 전체: 그 폰 주인의 메신저 대화(메시지째)·연락처 상태·모든 SNS 피드·화면 설정(`prefs`, 화면이 주고받음).
//! - 불러오기는 늘 새 id로 더한다(덮어쓰지 않음). 같은 상대와의 대화가 이미 있으면 그 대화는 건너뛴다.
//! - 초기화(전역 폰만): 메신저 대화와 SNS 게시물을 휴지통으로. 연락처·설정은 그대로.
use std::path::Path;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;

use crate::{
    db::{self, phone::Who},
    error::{AppError, Result},
    models::{
        conversation::{ConversationInput, MessageInput, PhoneContact},
        sns::{SnsCommentInput, SnsPost, SnsPostInput, APPS},
    },
};

pub const SNS_FORMAT: &str = "sandcastle.sns";
pub const PHONE_FORMAT: &str = "sandcastle.phone";
const VERSION: u32 = 1;
/// 불러온 SNS 그림을 두는 곳 (앱 데이터 폴더 아래)
const SNS_IMAGE_DIR: &str = "sns_images";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddedImage {
    ext: String,
    data: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PostDump {
    post: SnsPost,
    #[serde(default)]
    image: Option<EmbeddedImage>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedDump {
    app: String,
    posts: Vec<PostDump>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnsFile {
    format: String,
    version: u32,
    #[serde(flatten)]
    feed: FeedDump,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatDump {
    conversation: Value,
    messages: Vec<Value>,
    /// 상대 (페르소나 폰이면 캐릭터, 캐릭터 폰이면 meta에 적힌 상대)
    contact_kind: String,
    contact_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneFile {
    format: String,
    version: u32,
    owner_kind: String,
    owner_id: String,
    contacts: Vec<PhoneContact>,
    chats: Vec<ChatDump>,
    feeds: Vec<FeedDump>,
    #[serde(default)]
    prefs: Value,
}

#[derive(Debug, Clone, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PhoneDataSummary {
    pub chats: u32,
    pub messages: u32,
    pub posts: u32,
    pub contacts: u32,
    /// 같은 상대와의 대화가 이미 있거나 상대가 없어 건너뛴 대화
    pub skipped: u32,
    /// 불러온 화면 설정 (전체 불러오기만)
    pub prefs: Option<Value>,
}

/// SNS 피드 하나 (`host`가 있으면 대화방 폰 피드)
pub struct Feed<'a> {
    pub app: &'a str,
    pub owner_kind: &'a str,
    pub owner_id: &'a str,
    pub host: Option<&'a str>,
}

fn check_app(app: &str) -> Result<()> {
    if APPS.contains(&app) {
        Ok(())
    } else {
        Err(AppError::validation(format!("알 수 없는 SNS 앱: {app}"), None))
    }
}

fn embed(path: Option<&str>) -> Option<EmbeddedImage> {
    let p = Path::new(path?.trim());
    let bytes = std::fs::read(p).ok()?;
    Some(EmbeddedImage {
        ext: p.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

fn unembed(app_data_dir: &Path, img: &EmbeddedImage) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(&img.data).ok()?;
    let ext: String = img.ext.chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let dir = app_data_dir.join(SNS_IMAGE_DIR);
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{}.{}", uuid::Uuid::new_v4(), if ext.is_empty() { "png" } else { &ext }));
    std::fs::write(&path, bytes).ok()?;
    Some(path.to_string_lossy().into_owned())
}

async fn dump_feed(db: &SqlitePool, feed: &Feed<'_>) -> Result<FeedDump> {
    let posts = db::sns::get_all_sns_posts(db, feed.app, feed.owner_kind, feed.owner_id, feed.host).await?;
    Ok(FeedDump {
        app: feed.app.to_string(),
        posts: posts
            .into_iter()
            .map(|post| PostDump {
                image: embed(post.image_path.as_deref()),
                post,
            })
            .collect(),
    })
}

/// 피드에 게시물을 새 id로 더한다 (오래된 것부터). 더한 개수
async fn load_feed(db: &SqlitePool, app_data_dir: &Path, feed: &Feed<'_>, dump: FeedDump) -> Result<u32> {
    let mut n = 0;
    for PostDump { post, image } in dump.posts.into_iter().rev() {
        let image_path = match &image {
            Some(img) => unembed(app_data_dir, img),
            None => post.image_path.clone().filter(|p| Path::new(p).exists()),
        };
        let id = db::sns::upsert_sns_posts(
            db,
            &SnsPostInput {
                id: None,
                app: feed.app.to_string(),
                owner_kind: feed.owner_kind.to_string(),
                owner_id: feed.owner_id.to_string(),
                author_kind: post.author_kind,
                author_id: post.author_id,
                author_name: post.author_name,
                handle: post.handle,
                caption: post.caption,
                image_prompt: post.image_prompt,
                image_path,
                location: post.location,
                likes: post.likes,
                liked: post.liked,
                meta: post.meta,
                created_at: Some(post.created_at),
                host_conversation_id: feed.host.map(str::to_string),
            },
        )
        .await?;
        for c in post.comments {
            db::sns::upsert_sns_comments(
                db,
                &SnsCommentInput {
                    id: None,
                    post_id: id.clone(),
                    author_kind: c.author_kind,
                    author_id: c.author_id,
                    author_name: c.author_name,
                    text: c.text,
                    created_at: Some(c.created_at),
                },
            )
            .await?;
        }
        n += 1;
    }
    Ok(n)
}

pub async fn export_sns(db: &SqlitePool, feed: &Feed<'_>, path: &Path) -> Result<u32> {
    check_app(feed.app)?;
    let dump = dump_feed(db, feed).await?;
    let n = dump.posts.len() as u32;
    let file = SnsFile {
        format: SNS_FORMAT.into(),
        version: VERSION,
        feed: dump,
    };
    std::fs::write(path, serde_json::to_vec_pretty(&file)?)?;
    Ok(n)
}

pub async fn import_sns(db: &SqlitePool, app_data_dir: &Path, feed: &Feed<'_>, path: &Path) -> Result<u32> {
    check_app(feed.app)?;
    let file: SnsFile = serde_json::from_slice(&std::fs::read(path)?).map_err(|e| AppError::validation(format!("SNS 파일을 읽을 수 없습니다: {e}"), None))?;
    if file.format != SNS_FORMAT {
        return Err(AppError::validation("SNS 내보내기 파일이 아닙니다", None));
    }
    load_feed(db, app_data_dir, feed, file.feed).await
}

/// 전역 폰의 메신저 대화 id와 상대
pub(crate) async fn phone_chats(db: &SqlitePool, owner: Who<'_>) -> Result<Vec<(String, String, String)>> {
    let rows: Vec<(String, String, Option<String>, Option<String>)> = if owner.kind == "character" {
        sqlx::query_as(
            "SELECT id, character_id, json_extract(meta, '$.phone.contact.kind'), json_extract(meta, '$.phone.contact.id') FROM conversations
             WHERE mode = 'phone' AND host_conversation_id IS NULL AND json_valid(meta)
               AND json_extract(meta, '$.phone.owner.kind') = 'character' AND json_extract(meta, '$.phone.owner.id') = ?",
        )
        .bind(owner.id)
        .fetch_all(db)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id, character_id, NULL, NULL FROM conversations
             WHERE mode = 'phone' AND host_conversation_id IS NULL AND persona_id = ?
               AND (meta IS NULL OR NOT json_valid(meta) OR json_extract(meta, '$.phone.owner') IS NULL)",
        )
        .bind(owner.id)
        .fetch_all(db)
        .await?
    };
    Ok(rows
        .into_iter()
        .filter_map(|(id, char_id, kind, cid)| match (kind, cid) {
            (Some(k), Some(c)) => Some((id, k, c)),
            (None, None) => Some((id, "character".into(), char_id)),
            _ => None,
        })
        .collect())
}

async fn owner_feeds(db: &SqlitePool, owner: Who<'_>) -> Result<Vec<FeedDump>> {
    let mut feeds = vec![];
    for app in APPS {
        let feed = Feed {
            app,
            owner_kind: owner.kind,
            owner_id: owner.id,
            host: None,
        };
        let dump = dump_feed(db, &feed).await?;
        if !dump.posts.is_empty() {
            feeds.push(dump);
        }
    }
    Ok(feeds)
}

pub async fn export_phone(db: &SqlitePool, owner: Who<'_>, prefs: Value, path: &Path) -> Result<PhoneDataSummary> {
    let mut sum = PhoneDataSummary::default();
    let mut chats = vec![];
    for (id, kind, cid) in phone_chats(db, owner).await? {
        let conv = db::conversation::get_conversation(db, &id).await?;
        let messages = db::conversation::get_messages(db, &id, i64::MAX, None).await?;
        sum.messages += messages.len() as u32;
        chats.push(ChatDump {
            conversation: serde_json::to_value(&conv)?,
            messages: messages.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>()?,
            contact_kind: kind,
            contact_id: cid,
        });
    }
    let contacts = db::phone::list_contacts(db, owner).await?;
    let feeds = owner_feeds(db, owner).await?;
    sum.chats = chats.len() as u32;
    sum.contacts = contacts.len() as u32;
    sum.posts = feeds.iter().map(|f| f.posts.len() as u32).sum();
    let file = PhoneFile {
        format: PHONE_FORMAT.into(),
        version: VERSION,
        owner_kind: owner.kind.into(),
        owner_id: owner.id.into(),
        contacts,
        chats,
        feeds,
        prefs,
    };
    std::fs::write(path, serde_json::to_vec_pretty(&file)?)?;
    Ok(sum)
}

async fn exists(db: &SqlitePool, kind: &str, id: &str) -> Result<bool> {
    let sql = if kind == "persona" {
        "SELECT COUNT(*) FROM personas WHERE id = ?"
    } else {
        "SELECT COUNT(*) FROM characters WHERE id = ?"
    };
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).bind(id).fetch_one(db).await?;
    Ok(n > 0)
}

/// 다른 폰 주인의 데이터도 지금 주인에게 불러온다 (같은 종류의 폰끼리만: 페르소나 폰 ↔ 페르소나 폰)
pub async fn import_phone(db: &SqlitePool, app_data_dir: &Path, owner: Who<'_>, path: &Path) -> Result<PhoneDataSummary> {
    let file: PhoneFile = serde_json::from_slice(&std::fs::read(path)?).map_err(|e| AppError::validation(format!("폰 파일을 읽을 수 없습니다: {e}"), None))?;
    if file.format != PHONE_FORMAT {
        return Err(AppError::validation("폰 내보내기 파일이 아닙니다", None));
    }
    if file.owner_kind != owner.kind {
        return Err(AppError::validation("다른 종류의 폰(페르소나·캐릭터)에서 내보낸 파일입니다", None));
    }
    let mut sum = PhoneDataSummary::default();

    for c in &file.contacts {
        if !exists(db, &c.contact_kind, &c.contact_id).await? {
            continue;
        }
        let who = Who {
            kind: &c.contact_kind,
            id: &c.contact_id,
        };
        db::phone::add_contact(db, owner, who).await?;
        if !c.status.is_empty() {
            db::phone::set_status(db, owner, who, &c.status).await?;
        }
        if c.proactive {
            db::phone::set_proactive(db, owner, who, true).await?;
        }
        sum.contacts += 1;
    }

    let existing: Vec<(String, String)> = phone_chats(db, owner).await?.into_iter().map(|(_, k, c)| (k, c)).collect();
    for chat in file.chats {
        if existing.contains(&(chat.contact_kind.clone(), chat.contact_id.clone())) || !exists(db, &chat.contact_kind, &chat.contact_id).await? {
            sum.skipped += 1;
            continue;
        }
        let mut input: ConversationInput =
            serde_json::from_value(chat.conversation).map_err(|e| AppError::validation(format!("대화 데이터를 읽을 수 없습니다: {e}"), None))?;
        input.host_conversation_id = None;
        input.mode = "phone".into();
        if owner.kind == "character" {
            input.character_id = owner.id.into();
            let meta = input.meta.get_or_insert_with(|| serde_json::json!({}));
            if let Some(m) = meta.as_object_mut() {
                m.insert(
                    "phone".into(),
                    serde_json::json!({ "owner": { "kind": owner.kind, "id": owner.id }, "contact": { "kind": chat.contact_kind, "id": chat.contact_id } }),
                );
            }
        } else {
            input.persona_id = owner.id.into();
            input.character_id = chat.contact_id.clone();
        }
        let conv = db::conversation::create_conversation(db, input).await?;
        for (i, mv) in chat.messages.into_iter().enumerate() {
            let created_at = mv["createdAt"].as_i64().unwrap_or(conv.created_at + i as i64);
            let mut m: MessageInput = serde_json::from_value(mv).map_err(|e| AppError::validation(format!("메시지 데이터를 읽을 수 없습니다: {e}"), None))?;
            m.conversation_id = conv.id.clone();
            db::conversation::insert_message_at(db, m, created_at).await?;
            sum.messages += 1;
        }
        sum.chats += 1;
    }

    for dump in file.feeds {
        if check_app(&dump.app).is_err() {
            continue;
        }
        let app = dump.app.clone();
        let feed = Feed {
            app: &app,
            owner_kind: owner.kind,
            owner_id: owner.id,
            host: None,
        };
        sum.posts += load_feed(db, app_data_dir, &feed, dump).await?;
    }
    sum.prefs = Some(file.prefs).filter(|p| !p.is_null());
    Ok(sum)
}

/// 초기화할 것: 전역 폰의 메신저 대화 id와 SNS 게시물 id (휴지통으로 옮기는 건 부르는 쪽)
pub async fn reset_targets(db: &SqlitePool, owner: Who<'_>) -> Result<(Vec<String>, Vec<String>)> {
    let chats = phone_chats(db, owner).await?.into_iter().map(|(id, _, _)| id).collect();
    let posts: Vec<String> = sqlx::query_scalar("SELECT id FROM sns_posts WHERE owner_kind = ? AND owner_id = ? AND host_conversation_id IS NULL")
        .bind(owner.kind)
        .bind(owner.id)
        .fetch_all(db)
        .await?;
    Ok((chats, posts))
}

#[cfg(test)]
#[path = "phone_data_tests.rs"]
mod tests;
