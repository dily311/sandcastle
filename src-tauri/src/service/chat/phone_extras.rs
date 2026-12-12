//! 폰 메신저 부가 기능 (5-K, ADR-039): 송금 카드·이모티콘.
//!
//! - 송금: 글 줄 `<transfer amount="30000" memo="…"/>` = 카드. 상태는 메시지 meta `transfer.status`(없으면 대기).
//!   AI에게 보내는 기록에는 상태를 태그에 붙여 준다(`status="accepted"`). AI는 `<transfer-accept/>`·`<transfer-return/>`로
//!   내 마지막 대기 송금을 받거나 돌려준다(태그는 저장 글에서 뗌).
//! - 이모티콘: 글 줄 `<sticker>팩/이름</sticker>` (5-K-3)

/// 폰 대화 규칙 (송금, 이모티콘이 있으면 그 이름들)
pub fn rule(char_name: &str, user_name: &str, stickers: &[String]) -> String {
    let mut s = format!(
        "[Messenger features] Money transfers appear on their own line as <transfer amount=\"N\" memo=\"…\"/> (amount in KRW), with status=\"accepted\" or \"returned\" once handled. \
{char_name} may send money the same way. To accept {user_name}'s latest pending transfer write <transfer-accept/>, to send it back write <transfer-return/>."
    );
    if !stickers.is_empty() {
        s.push_str(&format!(
            "\nEmoticons appear on their own line as <sticker>name</sticker> (a title attribute, if any, says what it means). {char_name} can use these packs. When a sticker fits the mood, send a separate line with the exact pack/name, e.g. <sticker>{}</sticker>. Do not include the description or invent other names. Available stickers: {}.",
            stickers[0].split(" — ").next().unwrap_or_default(),
            stickers.join(", ")
        ));
    }
    s
}

/// 폰 시각 규칙 (매 턴): `clock`은 "YYYY-MM-DD HH:MM" (폰 설정의 시계, 미리 쓰는 선톡은 보일 시각)
pub fn clock_rule(clock: &str, char_name: &str, user_name: &str) -> String {
    crate::service::app_prompts::phone_clock(&clock_text(clock), char_name, user_name)
}

/// "YYYY-MM-DD HH:MM" → "YYYY-MM-DD (Thu) HH:MM" (날짜를 못 읽으면 그대로)
fn clock_text(clock: &str) -> String {
    let Some((date, time)) = clock.trim().split_once(' ') else {
        return clock.trim().to_string();
    };
    match chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(d) => format!("{date} ({}) {time}", d.format("%a")),
        Err(_) => clock.trim().to_string(),
    }
}

/// AI가 송금을 받거나 돌려줌
#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub enum TransferAction {
    #[default]
    None,
    Accept,
    Return,
}

/// 응답에서 받기·돌려주기 태그를 뗀다 (둘 다 있으면 먼저 나온 것)
pub fn take_tags(text: &str) -> (String, TransferAction) {
    let mut t = text.to_string();
    let mut action = TransferAction::None;
    let first = |t: &str, tags: &[&str]| tags.iter().filter_map(|g| t.find(g)).min();
    let acc = first(&t, &["<transfer-accept/>", "<transfer-accept />"]);
    let ret = first(&t, &["<transfer-return/>", "<transfer-return />"]);
    match (acc, ret) {
        (Some(a), Some(r)) => action = if a < r { TransferAction::Accept } else { TransferAction::Return },
        (Some(_), None) => action = TransferAction::Accept,
        (None, Some(_)) => action = TransferAction::Return,
        _ => {}
    }
    for tag in ["<transfer-accept/>", "<transfer-accept />", "<transfer-return/>", "<transfer-return />"] {
        t = t.replace(tag, "");
    }
    (t.trim().to_string(), action)
}

/// 글에 송금 카드가 있는가
pub fn has_transfer(content: &str) -> bool {
    content
        .lines()
        .any(|l| l.trim_start().starts_with("<transfer ") && l.trim_end().ends_with("/>"))
}

/// AI에게 보내는 기록: 송금 태그에 지금 상태를 붙인다 (대기면 그대로)
pub fn with_transfer_status(content: &str, meta: Option<&serde_json::Value>) -> String {
    let status = meta.and_then(|m| m.pointer("/transfer/status")).and_then(|v| v.as_str()).unwrap_or("pending");
    if status == "pending" || !has_transfer(content) {
        return content.to_string();
    }
    content
        .lines()
        .map(|l| {
            let t = l.trim();
            if t.starts_with("<transfer ") && t.ends_with("/>") && !t.contains("status=") {
                format!("{} status=\"{status}\"/>", t.trim_end_matches("/>").trim_end())
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 이모티콘 태그 앞붙이 (갤러리 그림 태그 `sticker:<팩>`)
pub const STICKER_TAG: &str = "sticker:";

/// 이모티콘 하나의 이름 "팩/이름" (이름은 원래 파일 이름 또는 파일 이름에서 확장자를 뺀 것)
pub fn sticker_key(pack: &str, name: Option<&str>, path: &str) -> String {
    let base = name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| path.rsplit(['/', '\\']).next().unwrap_or(path));
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    format!("{}/{}", pack.trim(), stem.trim())
}

/// 이모티콘 목록 한 줄: "팩/이름" 또는 설명이 있으면 "팩/이름 — 설명" (5-L-1)
pub fn sticker_entry(key: &str, description: Option<&str>) -> String {
    match description.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("{key} — {d}"),
        None => key.to_string(),
    }
}

/// 대화방에서 쓸 이모티콘 팩 (meta.phoneStickerPacks). 없으면 None = 모든 팩
pub fn room_sticker_packs(meta: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let list = meta?.get("phoneStickerPacks")?.as_array()?;
    Some(list.iter().filter_map(|v| v.as_str().map(|s| s.trim().to_string())).collect())
}

/// 캐릭터에게 따로 지정하지 않았으면 기존의 방 공통 팩을 따른다. 빈 목록은 사용 안 함.
fn character_packs(meta: Option<&serde_json::Value>) -> Option<Vec<String>> {
    match meta.and_then(|m| m.get("phoneCharacterStickerPacks")).and_then(|p| p.as_array()) {
        Some(list) => Some(list.iter().filter_map(|v| v.as_str().map(|s| s.trim().to_owned())).collect()),
        None => room_sticker_packs(meta),
    }
}

/// 한 팩이 40개 이상이어도 다른 팩이 빠지지 않도록 번갈아 뽑는다.
fn select_stickers(mut by_pack: std::collections::BTreeMap<String, Vec<String>>, packs: Option<&[String]>) -> Vec<String> {
    let mut groups = Vec::new();
    let order = packs.map_or_else(|| by_pack.keys().cloned().collect::<Vec<_>>(), |v| v.to_vec());
    for pack in order {
        if let Some(mut entries) = by_pack.remove(&pack) {
            entries.sort();
            entries.dedup();
            groups.push(entries.into_iter());
        }
    }
    let mut out = Vec::new();
    while out.len() < 40 {
        let before = out.len();
        out.extend(groups.iter_mut().filter_map(Iterator::next).take(40 - before));
        if out.len() == before {
            break;
        }
    }
    out
}

/// AI가 보낼 수 있는 이모티콘 ("팩/이름 — 설명", 40개까지): 갤러리에서 `sticker:<팩>` 태그가 붙은 그림.
pub fn sticker_names(app: &tauri::AppHandle, meta: Option<&serde_json::Value>) -> Vec<String> {
    let packs = character_packs(meta);
    if packs.as_ref().is_some_and(Vec::is_empty) {
        return vec![];
    }
    use tauri::Manager;
    let Ok(dir) = app.path().app_data_dir() else { return vec![] };
    let mut by_pack = std::collections::BTreeMap::<String, Vec<String>>::new();
    for g in crate::service::plugins::list_images(&dir.join("generated")) {
        for pack in g.tags.iter().filter_map(|t| t.strip_prefix(STICKER_TAG)).map(str::trim) {
            let key = sticker_key(pack, g.name.as_deref(), &g.path);
            by_pack.entry(pack.to_owned()).or_default().push(sticker_entry(&key, g.description.as_deref()));
        }
    }
    select_stickers(by_pack, packs.as_deref())
}

/// 새 폰 대화방 meta에 기본값(배경화면·이모티콘 팩)을 넣는다. 이미 있는 칸은 그대로
pub fn fill_room_defaults(meta: &mut Option<serde_json::Value>, d: &crate::models::settings::PhoneRoomDefaults) {
    if d.wallpaper.is_none() && d.sticker_packs.is_none() {
        return;
    }
    let m = meta.get_or_insert_with(|| serde_json::json!({}));
    let Some(o) = m.as_object_mut() else { return };
    if let Some(w) = d.wallpaper.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
        o.entry("phoneWallpaper").or_insert_with(|| serde_json::json!(w));
    }
    if let Some(packs) = &d.sticker_packs {
        o.entry("phoneStickerPacks").or_insert_with(|| serde_json::json!(packs));
    }
}

/// 폰 주인(`kind`, `id`)의 새 대화방 기본값을 meta에 넣는다 (메신저 설정)
pub fn apply_room_defaults(app: &tauri::AppHandle, owner_kind: &str, owner_id: &str, meta: &mut Option<serde_json::Value>) {
    use tauri::Manager;
    let d = app
        .try_state::<crate::sys::settings::SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| {
            s.0.lock()
                .ok()
                .and_then(|p| p.phone.room_defaults.get(&format!("{owner_kind}:{owner_id}")).cloned())
        });
    if let Some(d) = d {
        fill_room_defaults(meta, &d);
    }
}

/// 송금 상태 바꾸기: 대기인 송금 카드만 (받기·돌려주기는 한 번)
pub async fn set_transfer_status(db: &crate::db::conn::DbPool, message_id: &str, status: &str) -> Result<bool, crate::error::AppError> {
    if !matches!(status, "accepted" | "returned") {
        return Err(crate::error::AppError::validation("송금 상태는 accepted·returned만", None));
    }
    let m = crate::db::chat_ui::get_message(db, message_id).await?;
    let cur = m
        .meta
        .as_ref()
        .and_then(|v| v.pointer("/transfer/status"))
        .and_then(|v| v.as_str())
        .unwrap_or("pending");
    if !has_transfer(&m.content) || cur != "pending" {
        return Ok(false);
    }
    let mut meta = m.meta.clone().filter(|v| v.is_object()).unwrap_or_else(|| serde_json::json!({}));
    meta["transfer"] = serde_json::json!({ "status": status, "at": chrono::Utc::now().timestamp_millis() });
    crate::db::conversation::update_message(db, &m.id, &m.content, &Some(meta)).await?;
    Ok(true)
}

/// AI의 받기·돌려주기를 내 마지막 대기 송금에 적용
pub async fn apply_action(db: &crate::db::conn::DbPool, conversation_id: &str, action: TransferAction) -> Result<bool, crate::error::AppError> {
    let status = match action {
        TransferAction::None => return Ok(false),
        TransferAction::Accept => "accepted",
        TransferAction::Return => "returned",
    };
    let msgs = crate::db::conversation::get_messages(db, conversation_id, 50, None).await?;
    let pending = msgs.iter().rev().find(|m| {
        m.role == "user"
            && has_transfer(&m.content)
            && m.meta
                .as_ref()
                .and_then(|v| v.pointer("/transfer/status"))
                .and_then(|v| v.as_str())
                .unwrap_or("pending")
                == "pending"
    });
    match pending {
        Some(m) => set_transfer_status(db, &m.id, status).await,
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_sticker_preferences_are_independent_and_balanced() {
        let mut meta = serde_json::json!({"phoneStickerPacks": ["common"]});
        assert_eq!(character_packs(Some(&meta)).unwrap(), ["common"]);
        meta["phoneCharacterStickerPacks"] = serde_json::json!([]);
        assert!(character_packs(Some(&meta)).unwrap().is_empty());
        meta["phoneCharacterStickerPacks"] = serde_json::json!(["gift", "large"]);
        let groups = std::collections::BTreeMap::from([
            ("large".into(), (0..50).map(|i| format!("large/{i}")).collect()),
            ("gift".into(), vec!["gift/happy — smile".into()]),
            ("common".into(), vec!["common/a".into()]),
        ]);
        let entries = select_stickers(groups, character_packs(Some(&meta)).as_deref());
        assert_eq!(entries.len(), 40);
        assert!(!entries.iter().any(|s| s.starts_with("common/")));
        assert!(rule("A", "B", &entries).contains("<sticker>gift/happy</sticker>"));
        assert_eq!(room_sticker_packs(Some(&meta)).unwrap(), ["common"]);
    }

    #[test]
    fn clock_rule_names_the_weekday_and_both_sides() {
        let r = clock_rule("2026-12-10 09:30", "세라", "민");
        assert!(r.contains("2026-12-10 (Thu) 09:30"), "{r}");
        assert!(r.contains("세라") && r.contains("민"), "{r}");
        // 날짜를 못 읽으면 그대로
        assert!(clock_rule("어느 날 밤", "세라", "민").contains("어느 날 밤"));
    }

    #[test]
    fn takes_accept_or_return() {
        assert_eq!(take_tags("고마워! <transfer-accept/>"), ("고마워!".into(), TransferAction::Accept));
        assert_eq!(take_tags("이건 못 받아 <transfer-return />"), ("이건 못 받아".into(), TransferAction::Return));
        assert_eq!(
            take_tags("<transfer-return/> 아니 <transfer-accept/>").1,
            TransferAction::Return,
            "먼저 나온 것"
        );
        assert_eq!(take_tags("그냥 답").1, TransferAction::None);
    }

    #[test]
    fn marks_status_for_the_ai() {
        let c = "밥값!\n<transfer amount=\"30000\" memo=\"점심\"/>";
        assert!(has_transfer(c));
        let meta = serde_json::json!({ "transfer": { "status": "accepted" } });
        assert_eq!(
            with_transfer_status(c, Some(&meta)),
            "밥값!\n<transfer amount=\"30000\" memo=\"점심\" status=\"accepted\"/>"
        );
        assert_eq!(with_transfer_status(c, None), c, "대기는 그대로");
        assert!(!has_transfer("송금 얘기만"));
        assert!(rule("세라", "민", &["팩/하트".into()]).contains("팩/하트"));
        assert!(!rule("세라", "민", &[]).contains("Emoticons"));
        assert_eq!(sticker_key("곰", Some("안녕.png"), "x"), "곰/안녕");
        assert_eq!(sticker_key("곰", None, "C:\\gen\\웃음.webp"), "곰/웃음");
        assert_eq!(sticker_key(" 곰 ", Some(""), "a/b/화남.gif"), "곰/화남");
        assert_eq!(sticker_entry("곰/안녕", Some(" 손 흔들며 인사 ")), "곰/안녕 — 손 흔들며 인사");
        assert_eq!(sticker_entry("곰/안녕", Some("")), "곰/안녕");
        assert_eq!(room_sticker_packs(None), None);
        let d = crate::models::settings::PhoneRoomDefaults {
            wallpaper: Some("preset:dusk".into()),
            sticker_packs: Some(vec!["곰".into()]),
        };
        let mut meta = None;
        fill_room_defaults(&mut meta, &d);
        assert_eq!(meta, Some(serde_json::json!({ "phoneWallpaper": "preset:dusk", "phoneStickerPacks": ["곰"] })));
        let mut meta = Some(serde_json::json!({ "phoneWallpaper": "sea", "phone": {} }));
        fill_room_defaults(&mut meta, &d);
        assert_eq!(
            meta,
            Some(serde_json::json!({ "phoneWallpaper": "sea", "phone": {}, "phoneStickerPacks": ["곰"] }))
        );
        let mut meta = None;
        fill_room_defaults(&mut meta, &Default::default());
        assert_eq!(meta, None);
        assert_eq!(room_sticker_packs(Some(&serde_json::json!({}))), None);
        assert_eq!(
            room_sticker_packs(Some(&serde_json::json!({ "phoneStickerPacks": [" 곰 ", 3] }))),
            Some(vec!["곰".to_string()])
        );
    }
}
