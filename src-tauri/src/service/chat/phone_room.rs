//! 폰 채팅방 멤버: 개인 채팅방과 단체 채팅방은 같은 방이다 (멤버 수만 다름).
//! - 개인 채팅방에 초대하면 그 방이 그대로 단체 채팅방(meta.phone.contact.kind = "group")이 되고 기록이 이어진다
//! - 나가기: 폰 주인만 빠지고(withOwner = false) 남은 멤버끼리 대화한다 (M69)
//! - AI 초대 (`<invite>이름</invite>`, 기본 꺼짐): 답하는 쪽이 캐릭터·출연진이나 나간 폰 주인을 부른다
use serde_json::{json, Value};

use crate::{
    db::{conn::DbPool, conversation as conv_db},
    error::AppError,
    models::conversation::{Conversation, PhoneGroupMember},
};

use super::phone::{group_members, group_with_owner, phone_meta};

/// 채팅방의 폰 주인 (종류, id). 페르소나 폰의 개인 채팅방(meta.phone 없음)은 대화의 페르소나
pub async fn owner_of(db: &DbPool, conv: &Conversation) -> (String, String) {
    match phone_meta(conv.meta.as_ref()) {
        Some(m) => (m.owner_kind, m.owner_id),
        None => ("persona".into(), conv_db::resolve_conv_persona(db, &conv.persona_id, &conv.character_id).await),
    }
}

/// 지금 멤버 (나 빼고): 단체 채팅방은 멤버 목록, 개인 채팅방은 상대 한 사람
pub fn members_of(conv: &Conversation) -> Vec<PhoneGroupMember> {
    if let Some(g) = group_members(conv.meta.as_ref()) {
        return g.into_iter().map(|(kind, id)| PhoneGroupMember { kind, id }).collect();
    }
    match phone_meta(conv.meta.as_ref()) {
        Some(m) => vec![PhoneGroupMember {
            kind: m.contact_kind,
            id: m.contact_id,
        }],
        None => vec![PhoneGroupMember {
            kind: "character".into(),
            id: conv.character_id.clone(),
        }],
    }
}

/// 멤버를 meta에 적은 새 값. 개인 채팅방이면 단체 채팅방 모양으로 바꾼다 (다른 meta 칸은 그대로)
pub fn members_meta(conv: &Conversation, owner: (&str, &str), members: &[PhoneGroupMember], with_owner: bool) -> Value {
    let members_json = serde_json::to_value(members).unwrap_or_else(|_| json!([]));
    let mut meta = conv.meta.clone().filter(Value::is_object).unwrap_or_else(|| json!({}));
    if group_members(conv.meta.as_ref()).is_some() {
        meta["phone"]["group"]["members"] = members_json;
        meta["phone"]["group"]["withOwner"] = json!(with_owner);
    } else {
        meta["phone"] = json!({
            "owner": { "kind": owner.0, "id": owner.1 },
            "contact": { "kind": "group", "id": uuid::Uuid::new_v4().to_string() },
            "group": { "members": members_json, "withOwner": with_owner },
        });
    }
    meta
}

/// 멤버 저장
pub async fn save_members(db: &DbPool, conv: &Conversation, owner: (&str, &str), members: &[PhoneGroupMember], with_owner: bool) -> Result<(), AppError> {
    let meta = members_meta(conv, owner, members, with_owner);
    sqlx::query("UPDATE conversations SET meta = ?, updated_at = ? WHERE id = ?")
        .bind(meta.to_string())
        .bind(chrono::Utc::now().timestamp_millis())
        .bind(&conv.id)
        .execute(db)
        .await?;
    Ok(())
}

/// 다인봇(세계관 설정용) 캐릭터 카드인가 (프론트 `isMultiBotChar`와 같은 규칙)
pub(super) fn multi_bot(tags: &[String]) -> bool {
    tags.iter().any(|t| {
        let t = t.trim();
        t.contains("다인봇") || matches!(t.to_ascii_lowercase().as_str(), "multichar" | "multi-char" | "multi char" | "group")
    })
}

/// 초대할 수 있는 사람 하나
#[derive(Debug, Clone, PartialEq)]
pub struct Invitee {
    pub kind: String,
    pub id: String,
    pub name: String,
}

/// 지금 초대할 수 있는 사람 (이미 방에 있는 사람 빼고). 나간 폰 주인도 포함.
/// 전역 폰: 캐릭터(다인봇 빼고, 캐릭터 폰이면 페르소나도). 대화방 폰: 그 대화방의 캐릭터 연락처와 출연진
pub async fn invitees(db: &DbPool, conv: &Conversation) -> Vec<Invitee> {
    let owner = owner_of(db, conv).await;
    let members = members_of(conv);
    let here = |kind: &str, id: &str| members.iter().any(|m| m.kind == kind && m.id == id) || (owner.0 == kind && owner.1 == id);
    let mut out: Vec<Invitee> = Vec::new();
    // 나간 방이면 나(폰 주인)도 다시 부를 수 있다
    if group_members(conv.meta.as_ref()).is_some() && !group_with_owner(conv.meta.as_ref()) {
        let name = match owner.0.as_str() {
            "persona" => conv_db::get_persona(db, &owner.1).await.ok().map(|p| p.name),
            "character" => conv_db::get_character(db, &owner.1).await.ok().map(|c| c.name),
            _ => None,
        };
        if let Some(name) = name {
            out.push(Invitee {
                kind: owner.0.clone(),
                id: owner.1.clone(),
                name,
            });
        }
    }
    match conv.host_conversation_id.as_deref() {
        Some(host_id) => {
            let Ok(host) = conv_db::get_conversation(db, host_id).await else { return out };
            let cast = super::cast::phone_cast(db, host_id, &host.character_id).await.unwrap_or_default();
            let mut chars = vec![host.character_id.clone()];
            chars.extend(
                crate::db::phone::list_chat_contacts(db, host_id)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| c.character_id),
            );
            for id in chars {
                if here("character", &id) || out.iter().any(|x| x.kind == "character" && x.id == id) {
                    continue;
                }
                if let Ok(c) = conv_db::get_character(db, &id).await {
                    // 출연진이 있는 대화방의 호스트 봇은 세계관 설정이라 부르지 않는다
                    if id == host.character_id && (!cast.is_empty() || multi_bot(&c.tags)) {
                        continue;
                    }
                    out.push(Invitee {
                        kind: "character".into(),
                        id,
                        name: c.name,
                    });
                }
            }
            for c in cast {
                if !here("cast", &c.id) {
                    out.push(Invitee {
                        kind: "cast".into(),
                        id: c.id,
                        name: c.name,
                    });
                }
            }
        }
        None => {
            for c in conv_db::get_all_characters(db).await.unwrap_or_default() {
                if !here("character", &c.id) && !multi_bot(&c.tags) {
                    out.push(Invitee {
                        kind: "character".into(),
                        id: c.id,
                        name: c.name,
                    });
                }
            }
            if owner.0 == "character" {
                for p in conv_db::get_all_personas(db).await.unwrap_or_default() {
                    if !here("persona", &p.id) && !out.iter().any(|x| x.kind == "persona" && x.id == p.id) {
                        out.push(Invitee {
                            kind: "persona".into(),
                            id: p.id,
                            name: p.name,
                        });
                    }
                }
            }
        }
    }
    out
}

/// 답에서 `<invite>이름</invite>` 이름들 (태그는 본문에 그대로 둔다 — 화면은 "초대했어요" 줄로 그림)
pub fn invite_names(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(start) = lower[i..].find("<invite>").map(|p| p + i) {
        let body = start + "<invite>".len();
        let Some(end) = lower[body..].find("</invite>").map(|p| p + body) else {
            break;
        };
        let name = text[body..end].trim().to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
        i = end + "</invite>".len();
    }
    out
}

/// AI가 부른 사람을 방에 넣는다. 이름이 맞는 사람만 (대소문자·앞뒤 공백 무시). 바뀌었으면 true
pub async fn apply_invites(db: &DbPool, conv: &Conversation, names: &[String]) -> Result<bool, AppError> {
    if names.is_empty() {
        return Ok(false);
    }
    let candidates = invitees(db, conv).await;
    let owner = owner_of(db, conv).await;
    let mut members = members_of(conv);
    let mut with_owner = group_members(conv.meta.as_ref()).is_none() || group_with_owner(conv.meta.as_ref());
    let mut changed = false;
    for n in names {
        let Some(x) = candidates.iter().find(|c| c.name.trim().eq_ignore_ascii_case(n.trim())) else {
            continue;
        };
        if x.kind == owner.0 && x.id == owner.1 {
            changed |= !with_owner;
            with_owner = true;
        } else if !members.iter().any(|m| m.kind == x.kind && m.id == x.id) {
            members.push(PhoneGroupMember {
                kind: x.kind.clone(),
                id: x.id.clone(),
            });
            changed = true;
        }
    }
    if changed {
        save_members(db, conv, (&owner.0, &owner.1), &members, with_owner).await?;
    }
    Ok(changed)
}

/// AI 초대 지시 (부를 사람이 있을 때만). 이름은 30명까지
pub async fn invite_rule(db: &DbPool, conv: &Conversation, char_name: &str, preset: &crate::service::app_prompts::PresetPrompts) -> Option<String> {
    let list = invitees(db, conv).await;
    if list.is_empty() {
        return None;
    }
    let names = list.iter().take(30).map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
    Some(crate::service::app_prompts::phone_invite(char_name, &names, preset))
}

/// 설정에서 켰는가 (기본 꺼짐)
pub fn ai_invite_enabled(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    app.try_state::<crate::sys::settings::SettingsState<crate::models::settings::PluginSetting>>()
        .and_then(|s| s.0.lock().ok().map(|p| p.phone.ai_invite))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(meta: Option<Value>) -> Conversation {
        Conversation {
            id: "c1".into(),
            title: "t".into(),
            character_id: "ch1".into(),
            persona_id: "p1".into(),
            world_info_ids: vec![],
            mode: "phone".into(),
            meta,
            pinned: false,
            images_enabled: false,
            created_at: 0,
            updated_at: 0,
            message_count: 0,
            folder_id: None,
            prompt_preset_id: None,
            api_profile_id: None,
            model: None,
            last_message_at: None,
            read_mode: false,
            host_conversation_id: None,
        }
    }

    #[test]
    fn finds_invite_names() {
        assert_eq!(invite_names("하이\n<invite> 민지 </invite>\n유나: <INVITE>Kai</INVITE>"), vec!["민지", "Kai"]);
        assert!(invite_names("<invite></invite> <invite>열림").is_empty());
    }

    #[test]
    fn one_to_one_becomes_group_room_in_place() {
        let c = conv(Some(json!({ "phoneWallpaper": "sea" })));
        assert_eq!(
            members_of(&c),
            vec![PhoneGroupMember {
                kind: "character".into(),
                id: "ch1".into()
            }]
        );
        let members = vec![
            PhoneGroupMember {
                kind: "character".into(),
                id: "ch1".into(),
            },
            PhoneGroupMember {
                kind: "character".into(),
                id: "ch2".into(),
            },
        ];
        let meta = members_meta(&c, ("persona", "p1"), &members, true);
        assert_eq!(meta["phoneWallpaper"], "sea");
        assert_eq!(meta["phone"]["owner"], json!({ "kind": "persona", "id": "p1" }));
        assert_eq!(meta["phone"]["contact"]["kind"], "group");
        assert_eq!(meta["phone"]["group"]["members"][1]["id"], "ch2");
        assert_eq!(meta["phone"]["group"]["withOwner"], true);
        // 이미 단체 채팅방이면 멤버·나만 바뀐다 (방 id 그대로)
        let g = conv(Some(meta.clone()));
        let left = members_meta(&g, ("persona", "p1"), &members, false);
        assert_eq!(left["phone"]["contact"]["id"], meta["phone"]["contact"]["id"]);
        assert_eq!(left["phone"]["group"]["withOwner"], false);
    }

    #[test]
    fn character_phone_contact_is_the_member() {
        let c = conv(Some(
            json!({ "phone": { "owner": { "kind": "character", "id": "ch1" }, "contact": { "kind": "persona", "id": "p2" } } }),
        ));
        assert_eq!(
            members_of(&c),
            vec![PhoneGroupMember {
                kind: "persona".into(),
                id: "p2".into()
            }]
        );
    }

    #[test]
    fn multi_bot_tags() {
        assert!(multi_bot(&["다인봇 세계관".into()]));
        assert!(multi_bot(&["Group".into()]));
        assert!(!multi_bot(&["학교".into()]));
    }
}
