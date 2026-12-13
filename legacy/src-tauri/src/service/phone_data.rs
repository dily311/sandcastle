//! 폰 데이터 내보내기·불러오기·초기화 (M48-11). 파일 하나(JSON)로 옮긴다.
//!
//! - SNS 피드 하나: 그 앱·피드의 게시물·댓글·반응. 그림은 파일 내용을 같이 넣는다(base64).
//! - 전역 폰 전체: 그 폰 주인의 메신저 대화(메시지째)·연락처 상태·모든 SNS 피드·화면 설정(`prefs`, 화면이 주고받음).
//! - 불러오기는 늘 새 id로 더한다(덮어쓰지 않음). 같은 상대와의 대화가 이미 있으면 그 대화는 건너뛴다.
//! - 대화방 폰 전체(M49): 그 대화방 폰의 메신저 대화·SNS·화면 설정. 출연진은 이름으로 다시 찾는다.
//! - 메시지·대화에 붙은 그림(첨부·그린 사진·배경)도 파일째 넣는다(`files`, 원래 경로 → 내용).
//! - 초기화: 메신저 대화와 SNS 게시물을 휴지통으로. 연락처·설정은 그대로.
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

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
/// 불러온 메시지·대화 그림을 두는 곳
const PHONE_IMAGE_DIR: &str = "phone_images";
const IMAGE_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "avif", "bmp"];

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
    /// 상대 이름 (대화방 폰 출연진을 다른 대화방에서 다시 찾을 때)
    #[serde(default)]
    contact_name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CastRef {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneFile {
    format: String,
    version: u32,
    /// 대화방 폰에서 내보냈는지
    #[serde(default)]
    room: bool,
    owner_kind: String,
    owner_id: String,
    contacts: Vec<PhoneContact>,
    chats: Vec<ChatDump>,
    feeds: Vec<FeedDump>,
    /// 대화방 폰의 출연진 (id·이름)
    #[serde(default)]
    cast: Vec<CastRef>,
    /// 대화방 폰에 더한 캐릭터
    #[serde(default)]
    room_characters: Vec<String>,
    /// 원래 경로 → 그림 내용
    #[serde(default)]
    files: BTreeMap<String, EmbeddedImage>,
    #[serde(default)]
    prefs: Value,
}

/// 폰 하나: 전역 폰(주인) 또는 대화방 폰(대화방 id)
#[derive(Clone, Copy)]
pub enum PhoneScope<'a> {
    Global(Who<'a>),
    Room(&'a str),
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

fn unembed(app_data_dir: &Path, dir_name: &str, img: &EmbeddedImage) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(&img.data).ok()?;
    let ext: String = img.ext.chars().filter(char::is_ascii_alphanumeric).take(5).collect();
    let dir = app_data_dir.join(dir_name);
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

/// 값 안의 그림 파일 경로(절대 경로, 그림 확장자, 있는 파일)를 모아 내용을 넣는다
fn collect_files(v: &Value, out: &mut BTreeMap<String, EmbeddedImage>) {
    match v {
        Value::String(s) => {
            if s.len() > 1024 || out.contains_key(s) {
                return;
            }
            let p = Path::new(s);
            let image = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()));
            if image && p.is_absolute() && p.is_file() {
                if let Some(img) = embed(Some(s)) {
                    out.insert(s.clone(), img);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| collect_files(x, out)),
        Value::Object(o) => o.values().for_each(|x| collect_files(x, out)),
        _ => {}
    }
}

/// 값 안의 문자열 중 `map`에 있는 것을 바꾼다 (그림 경로, 출연진 id)
fn remap(v: &mut Value, map: &HashMap<String, String>) {
    match v {
        Value::String(s) => {
            if let Some(n) = map.get(s.as_str()) {
                *s = n.clone();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| remap(x, map)),
        Value::Object(o) => o.values_mut().for_each(|x| remap(x, map)),
        _ => {}
    }
}

fn remap_id(id: Option<String>, map: &HashMap<String, String>) -> Option<String> {
    id.map(|i| map.get(&i).cloned().unwrap_or(i))
}

/// 피드에 게시물을 새 id로 더한다 (오래된 것부터). 더한 개수. `ids`: 글쓴이 id 바꾸기 (대화방 폰 출연진)
async fn load_feed(db: &SqlitePool, app_data_dir: &Path, feed: &Feed<'_>, dump: FeedDump, ids: &HashMap<String, String>) -> Result<u32> {
    let mut n = 0;
    for PostDump { post, image } in dump.posts.into_iter().rev() {
        let image_path = match &image {
            Some(img) => unembed(app_data_dir, SNS_IMAGE_DIR, img),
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
                author_id: remap_id(post.author_id, ids),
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
                    author_id: remap_id(c.author_id, ids),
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
    load_feed(db, app_data_dir, feed, file.feed, &HashMap::new()).await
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
    Ok(contacts_of(rows))
}

/// 대화방 폰의 메신저 대화 id와 상대 (출연진이면 meta에 적힌 출연진, 아니면 캐릭터)
async fn room_chats(db: &SqlitePool, host: &str) -> Result<Vec<(String, String, String)>> {
    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, character_id,
                CASE WHEN json_valid(meta) THEN json_extract(meta, '$.phone.contact.kind') END,
                CASE WHEN json_valid(meta) THEN json_extract(meta, '$.phone.contact.id') END
         FROM conversations WHERE mode = 'phone' AND host_conversation_id = ? ORDER BY created_at",
    )
    .bind(host)
    .fetch_all(db)
    .await?;
    Ok(contacts_of(rows))
}

fn contacts_of(rows: Vec<(String, String, Option<String>, Option<String>)>) -> Vec<(String, String, String)> {
    rows.into_iter()
        .filter_map(|(id, char_id, kind, cid)| match (kind, cid) {
            (Some(k), Some(c)) => Some((id, k, c)),
            (None, None) => Some((id, "character".into(), char_id)),
            _ => None,
        })
        .collect()
}

async fn scope_chats(db: &SqlitePool, scope: PhoneScope<'_>) -> Result<Vec<(String, String, String)>> {
    match scope {
        PhoneScope::Global(owner) => phone_chats(db, owner).await,
        PhoneScope::Room(host) => room_chats(db, host).await,
    }
}

/// SNS 피드의 주인과 대화방 (대화방 폰이면 그 대화방의 페르소나)
async fn feed_owner(db: &SqlitePool, scope: PhoneScope<'_>) -> Result<(String, String, Option<String>)> {
    Ok(match scope {
        PhoneScope::Global(o) => (o.kind.into(), o.id.into(), None),
        PhoneScope::Room(h) => ("persona".into(), crate::service::sns::room_owner(db, h).await?, Some(h.into())),
    })
}

async fn owner_feeds(db: &SqlitePool, owner_kind: &str, owner_id: &str, host: Option<&str>) -> Result<Vec<FeedDump>> {
    let mut feeds = vec![];
    for app in APPS {
        let feed = Feed {
            app,
            owner_kind,
            owner_id,
            host,
        };
        let dump = dump_feed(db, &feed).await?;
        if !dump.posts.is_empty() {
            feeds.push(dump);
        }
    }
    Ok(feeds)
}

async fn host_conv(db: &SqlitePool, host: &str) -> Result<crate::models::conversation::Conversation> {
    db::conversation::get_conversation(db, host)
        .await
        .map_err(|_| AppError::not_found("대화방을 찾을 수 없습니다"))
}

pub async fn export_phone(db: &SqlitePool, scope: PhoneScope<'_>, prefs: Value, path: &Path) -> Result<PhoneDataSummary> {
    let mut sum = PhoneDataSummary::default();
    let mut chats = vec![];
    let mut files = BTreeMap::new();
    for (id, kind, cid) in scope_chats(db, scope).await? {
        let conv = db::conversation::get_conversation(db, &id).await?;
        let messages = db::conversation::get_messages(db, &id, i64::MAX, None).await?;
        sum.messages += messages.len() as u32;
        let conversation = serde_json::to_value(&conv)?;
        let messages: Vec<Value> = messages.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>()?;
        collect_files(&conversation, &mut files);
        messages.iter().for_each(|m| collect_files(m, &mut files));
        chats.push(ChatDump {
            conversation,
            messages,
            contact_kind: kind,
            contact_id: cid,
            contact_name: conv.title,
        });
    }
    collect_files(&prefs, &mut files);
    let (owner_kind, owner_id, host) = feed_owner(db, scope).await?;
    let (contacts, cast, room_characters) = match scope {
        PhoneScope::Global(owner) => (db::phone::list_contacts(db, owner).await?, vec![], vec![]),
        PhoneScope::Room(h) => {
            let hc = host_conv(db, h).await?;
            let cast = crate::service::chat::cast::phone_cast(db, h, &hc.character_id).await?;
            let chars = db::phone::list_chat_contacts(db, h).await?;
            (
                vec![],
                cast.into_iter().map(|m| CastRef { id: m.id, name: m.name }).collect(),
                chars.into_iter().map(|c| c.character_id).collect(),
            )
        }
    };
    let feeds = owner_feeds(db, &owner_kind, &owner_id, host.as_deref()).await?;
    sum.chats = chats.len() as u32;
    sum.contacts = contacts.len() as u32;
    sum.posts = feeds.iter().map(|f| f.posts.len() as u32).sum();
    let file = PhoneFile {
        format: PHONE_FORMAT.into(),
        version: VERSION,
        room: matches!(scope, PhoneScope::Room(_)),
        owner_kind,
        owner_id,
        contacts,
        chats,
        feeds,
        cast,
        room_characters,
        files,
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

/// 대화 하나를 새로 만들고 메시지를 넣는다 (그림 경로·출연진 id는 `map`으로 바꿔서)
async fn insert_chat(
    db: &SqlitePool,
    mut input: ConversationInput,
    messages: Vec<Value>,
    map: &HashMap<String, String>,
    sum: &mut PhoneDataSummary,
) -> Result<()> {
    input.mode = "phone".into();
    if input.meta.as_ref().and_then(Value::as_object).is_some_and(|o| o.is_empty()) {
        input.meta = None;
    }
    let conv = db::conversation::create_conversation(db, input).await?;
    for (i, mut mv) in messages.into_iter().enumerate() {
        remap(&mut mv, map);
        let created_at = mv["createdAt"].as_i64().unwrap_or(conv.created_at + i as i64);
        let mut m: MessageInput = serde_json::from_value(mv).map_err(|e| AppError::validation(format!("메시지 데이터를 읽을 수 없습니다: {e}"), None))?;
        m.conversation_id = conv.id.clone();
        db::conversation::insert_message_at(db, m, created_at).await?;
        sum.messages += 1;
    }
    sum.chats += 1;
    Ok(())
}

fn read_chat(chat: &ChatDump, map: &HashMap<String, String>) -> Result<ConversationInput> {
    let mut input: ConversationInput =
        serde_json::from_value(chat.conversation.clone()).map_err(|e| AppError::validation(format!("대화 데이터를 읽을 수 없습니다: {e}"), None))?;
    if let Some(m) = input.meta.as_mut() {
        remap(m, map);
        if let Some(o) = m.as_object_mut() {
            o.remove("phone");
        }
    }
    Ok(input)
}

fn set_phone_meta(input: &mut ConversationInput, owner: (&str, &str), contact: (&str, &str)) {
    let meta = input.meta.get_or_insert_with(|| serde_json::json!({}));
    if let Some(m) = meta.as_object_mut() {
        m.insert(
            "phone".into(),
            serde_json::json!({ "owner": { "kind": owner.0, "id": owner.1 }, "contact": { "kind": contact.0, "id": contact.1 } }),
        );
    }
}

/// 폰 파일을 지금 폰에 더한다. 전역 폰은 같은 종류의 폰끼리만(페르소나 폰 ↔ 페르소나 폰), 대화방 폰은 대화방 폰 파일만
pub async fn import_phone(db: &SqlitePool, app_data_dir: &Path, scope: PhoneScope<'_>, path: &Path) -> Result<PhoneDataSummary> {
    let file: PhoneFile = serde_json::from_slice(&std::fs::read(path)?).map_err(|e| AppError::validation(format!("폰 파일을 읽을 수 없습니다: {e}"), None))?;
    if file.format != PHONE_FORMAT {
        return Err(AppError::validation("폰 내보내기 파일이 아닙니다", None));
    }
    match scope {
        PhoneScope::Global(_) if file.room => return Err(AppError::validation("대화방 폰에서 내보낸 파일입니다. 대화방의 폰에서 불러오세요", None)),
        PhoneScope::Room(_) if !file.room => return Err(AppError::validation("전역 폰에서 내보낸 파일입니다. 폰 화면에서 불러오세요", None)),
        PhoneScope::Global(owner) if file.owner_kind != owner.kind => {
            return Err(AppError::validation("다른 종류의 폰(페르소나·캐릭터)에서 내보낸 파일입니다", None))
        }
        _ => {}
    }
    let mut sum = PhoneDataSummary::default();
    // 그림 파일 먼저: 원래 경로 → 이 기기의 새 경로
    let mut map: HashMap<String, String> = HashMap::new();
    for (orig, img) in &file.files {
        if let Some(p) = unembed(app_data_dir, PHONE_IMAGE_DIR, img) {
            map.insert(orig.clone(), p);
        }
    }
    match scope {
        PhoneScope::Global(owner) => import_global(db, owner, &file, &map, &mut sum).await?,
        PhoneScope::Room(host) => import_room(db, host, &file, &mut map, &mut sum).await?,
    }

    let (owner_kind, owner_id, host) = feed_owner(db, scope).await?;
    for dump in file.feeds {
        if check_app(&dump.app).is_err() {
            continue;
        }
        let app = dump.app.clone();
        let feed = Feed {
            app: &app,
            owner_kind: &owner_kind,
            owner_id: &owner_id,
            host: host.as_deref(),
        };
        sum.posts += load_feed(db, app_data_dir, &feed, dump, &map).await?;
    }
    let mut prefs = file.prefs;
    remap(&mut prefs, &map);
    sum.prefs = Some(prefs).filter(|p| !p.is_null());
    Ok(sum)
}

async fn import_global(db: &SqlitePool, owner: Who<'_>, file: &PhoneFile, map: &HashMap<String, String>, sum: &mut PhoneDataSummary) -> Result<()> {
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
    for chat in &file.chats {
        if existing.contains(&(chat.contact_kind.clone(), chat.contact_id.clone())) || !exists(db, &chat.contact_kind, &chat.contact_id).await? {
            sum.skipped += 1;
            continue;
        }
        let mut input = read_chat(chat, map)?;
        input.host_conversation_id = None;
        if owner.kind == "character" {
            input.character_id = owner.id.into();
            set_phone_meta(&mut input, (owner.kind, owner.id), (&chat.contact_kind, &chat.contact_id));
        } else {
            input.persona_id = owner.id.into();
            input.character_id = chat.contact_id.clone();
        }
        insert_chat(db, input, chat.messages.clone(), map, sum).await?;
    }
    Ok(())
}

/// 대화방 폰: 출연진은 id(같은 대화방) 또는 이름으로 찾고, 캐릭터는 이 대화방 폰 연락처에 더한다
async fn import_room(db: &SqlitePool, host: &str, file: &PhoneFile, map: &mut HashMap<String, String>, sum: &mut PhoneDataSummary) -> Result<()> {
    let hc = host_conv(db, host).await?;
    let cast = crate::service::chat::cast::phone_cast(db, host, &hc.character_id).await?;
    let find_cast = |id: &str, name: &str| {
        cast.iter()
            .find(|m| m.id == id)
            .or_else(|| cast.iter().find(|m| !name.is_empty() && m.name == name))
            .map(|m| m.id.clone())
    };
    // 파일의 출연진 id → 이 대화방의 출연진 id (게시물·메시지의 글쓴이도 같이 바꿈)
    let mut cast_ids: HashMap<String, String> = HashMap::new();
    for c in &file.cast {
        if let Some(n) = find_cast(&c.id, &c.name) {
            cast_ids.insert(c.id.clone(), n);
        }
    }
    for (old, new) in &cast_ids {
        if old != new {
            map.insert(old.clone(), new.clone());
        }
    }

    let mut in_room: Vec<String> = db::phone::list_chat_contacts(db, host).await?.into_iter().map(|c| c.character_id).collect();
    in_room.push(hc.character_id.clone());
    for id in &file.room_characters {
        if !in_room.contains(id) && exists(db, "character", id).await? {
            db::phone::add_chat_contact(db, host, id).await?;
            in_room.push(id.clone());
        }
    }

    let persona = db::conversation::resolve_conv_persona(db, &hc.persona_id, &hc.character_id).await;
    for chat in &file.chats {
        let contact = if chat.contact_kind == "cast" {
            cast_ids
                .get(&chat.contact_id)
                .cloned()
                .or_else(|| find_cast(&chat.contact_id, &chat.contact_name))
        } else if exists(db, "character", &chat.contact_id).await? {
            Some(chat.contact_id.clone())
        } else {
            None
        };
        let Some(contact) = contact else {
            sum.skipped += 1;
            continue;
        };
        let kind = if chat.contact_kind == "cast" { "cast" } else { "character" };
        if db::phone::find_hosted_phone_conversation(db, host, &persona, Who { kind, id: &contact })
            .await?
            .is_some()
        {
            sum.skipped += 1;
            continue;
        }
        if kind == "character" && !in_room.contains(&contact) {
            db::phone::add_chat_contact(db, host, &contact).await?;
            in_room.push(contact.clone());
        }
        let mut input = read_chat(chat, map)?;
        input.host_conversation_id = Some(host.into());
        input.persona_id = persona.clone();
        input.world_info_ids = hc.world_info_ids.clone();
        if kind == "cast" {
            input.character_id = hc.character_id.clone();
            set_phone_meta(&mut input, ("persona", &persona), ("cast", &contact));
        } else {
            input.character_id = contact.clone();
        }
        insert_chat(db, input, chat.messages.clone(), map, sum).await?;
    }
    Ok(())
}

/// 초기화할 것: 그 폰의 메신저 대화 id와 SNS 게시물 id (휴지통으로 옮기는 건 부르는 쪽)
pub async fn reset_targets(db: &SqlitePool, scope: PhoneScope<'_>) -> Result<(Vec<String>, Vec<String>)> {
    let chats = scope_chats(db, scope).await?.into_iter().map(|(id, _, _)| id).collect();
    let posts: Vec<String> = match scope {
        PhoneScope::Global(owner) => {
            sqlx::query_scalar("SELECT id FROM sns_posts WHERE owner_kind = ? AND owner_id = ? AND host_conversation_id IS NULL")
                .bind(owner.kind)
                .bind(owner.id)
                .fetch_all(db)
                .await?
        }
        PhoneScope::Room(host) => {
            sqlx::query_scalar("SELECT id FROM sns_posts WHERE host_conversation_id = ?")
                .bind(host)
                .fetch_all(db)
                .await?
        }
    };
    Ok((chats, posts))
}

#[cfg(test)]
#[path = "phone_data_tests.rs"]
mod tests;
