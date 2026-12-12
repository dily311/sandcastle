//! Route actual character-authored texts to hosted one-to-one phones.
//! Resolve names at commit time. The model cannot supply a database key.
use super::{
    phone_room::{self, Invitee},
    scene::Text,
};
use crate::{
    db::{
        cast, chat_ui, conversation,
        phone::{self, Who},
    },
    error::Result,
    models::conversation::{Conversation, ConversationInput, Message, MessageInput},
    service::timeline,
};
use serde_json::{json, Value};
use sqlx::SqliteConnection;

pub(super) struct Delivery {
    pub room: Conversation,
    sender: Invitee,
    body: String,
}

async fn contacts(db: &mut SqliteConnection, host: &Conversation) -> Result<Vec<Invitee>> {
    let mut cast = cast::list_character_cast(&mut *db, &host.character_id).await?;
    cast.extend(cast::list_conversation_cast(&mut *db, &host.id).await?);
    let off = cast::list_cast_off(&mut *db, &host.id).await?;
    let mut senders: Vec<_> = cast
        .into_iter()
        .filter(|m| m.enabled != 0 && !off.contains(&m.id))
        .map(|m| Invitee {
            kind: "cast".into(),
            id: m.id,
            name: m.name,
        })
        .collect();
    if senders.is_empty() {
        let ch = conversation::get_character(&mut *db, &host.character_id).await?;
        if !phone_room::multi_bot(&ch.tags) {
            senders.push(Invitee {
                kind: "character".into(),
                id: ch.id,
                name: ch.name,
            });
        }
    }
    let extra: Vec<(String, String)> =
        sqlx::query_as("SELECT c.id,c.name FROM chat_phone_contacts p JOIN characters c ON c.id=p.character_id WHERE p.host_conversation_id=? AND c.id<>?")
            .bind(&host.id)
            .bind(&host.character_id)
            .fetch_all(db)
            .await?;
    senders.extend(extra.into_iter().map(|(id, name)| Invitee {
        kind: "character".into(),
        id,
        name,
    }));
    Ok(senders)
}

fn resolve<'a>(contacts: &'a [Invitee], name: Option<&str>, primary: &str) -> Option<&'a Invitee> {
    if name.is_none() && contacts.len() == 1 && contacts[0].kind == "cast" {
        return contacts.first();
    }
    let mut matches = contacts
        .iter()
        .filter(|c| name.map_or(c.kind == "character" && c.id == primary, |n| c.name.trim().eq_ignore_ascii_case(n.trim())));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn private(room: &Conversation) -> bool {
    room.read_mode || room.meta.as_ref().is_some_and(|m| m["memoryPrivate"] == true || m["memoryOff"] == true)
}

/// Check every destination before creating a room. Unresolved/blocked texts remain in the story.
pub(super) async fn address(db: &mut SqliteConnection, host: &Conversation, persona: &str, defaults: Option<Value>, texts: &[Text]) -> Result<Vec<Delivery>> {
    if texts.is_empty() || host.mode != "chat" || host.host_conversation_id.is_some() {
        return Ok(vec![]);
    }
    let current = conversation::get_conversation(&mut *db, &host.id).await?;
    if current.mode != "chat"
        || current.persona_id != host.persona_id
        || current.character_id != host.character_id
        || private(&current)
        || sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM timeline_policy_pending WHERE id=?)")
            .bind(&host.id)
            .fetch_one(&mut *db)
            .await?
    {
        return Ok(vec![]);
    }
    let people = contacts(db, &current).await?;
    let mut grouped: Vec<(&Invitee, String)> = vec![];
    for text in texts {
        let Some(sender) = resolve(&people, text.from.as_deref(), &host.character_id) else {
            return Ok(vec![]);
        };
        if let Some((_, body)) = grouped.iter_mut().find(|(who, _)| *who == sender) {
            body.push('\n');
            body.push_str(&text.body);
        } else {
            grouped.push((sender, text.body.clone()));
        }
    }
    let mut checked = vec![];
    for (sender, body) in grouped {
        let contact = Who {
            kind: &sender.kind,
            id: &sender.id,
        };
        let room = if let Some(id) = phone::find_hosted_phone_conversation(&mut *db, &host.id, contact).await? {
            let room = conversation::get_conversation(&mut *db, &id).await?;
            if private(&room)
                || room.persona_id != host.persona_id
                || (sender.kind == "cast" && super::phone::phone_meta(room.meta.as_ref()).is_none_or(|p| p.owner_kind != "persona" || p.owner_id != persona))
            {
                return Ok(vec![]);
            }
            Some(room)
        } else {
            None
        };
        checked.push((sender, body, room));
    }
    let mut deliveries = vec![];
    for (sender, body, room) in checked {
        let room = match room {
            Some(room) => room,
            None => {
                let mut meta = defaults.clone();
                let character_id = if sender.kind == "cast" {
                    meta.get_or_insert_with(|| json!({}))["phone"] = json!({
                        "owner":{"kind":"persona","id":persona},
                        "contact":{"kind":"cast","id":sender.id}
                    });
                    host.character_id.clone()
                } else {
                    sender.id.clone()
                };
                conversation::create_conversation(
                    &mut *db,
                    ConversationInput {
                        title: sender.name.clone(),
                        character_id,
                        persona_id: host.persona_id.clone(),
                        host_conversation_id: Some(host.id.clone()),
                        mode: "phone".into(),
                        meta,
                        world_info_ids: host.world_info_ids.clone(),
                        images_enabled: Some(host.images_enabled),
                    },
                )
                .await?
            }
        };
        deliveries.push(Delivery {
            room,
            sender: sender.clone(),
            body,
        });
    }
    Ok(deliveries)
}

/// Called in the same transaction as the original story response, after it has a message ID.
pub(super) async fn deliver(db: &mut SqliteConnection, story: &mut Message, deliveries: Vec<Delivery>, parted: bool) -> Result<Vec<(Conversation, Message)>> {
    if deliveries.is_empty() {
        return Ok(vec![]);
    }
    let mut links = vec![];
    let mut sent = vec![];
    for Delivery { room, sender, body } in deliveries {
        if parted {
            timeline::transition_in(db, &story.conversation_id, &room.id, "").await?;
        }
        let msg = chat_ui::push_message_in(
            db,
            MessageInput {
                conversation_id: room.id.clone(),
                seq: 0,
                role: "assistant".into(),
                character_id: (sender.kind == "character").then(|| sender.id.clone()),
                name: Some(sender.name.clone()),
                content: body,
                meta: Some(json!({
                    "sender":{"type":"assistant","name":sender.name,"kind":sender.kind,"id":sender.id},
                    "info":{"storySource":{"conversationId":story.conversation_id,"messageId":story.id}}
                })),
            },
        )
        .await?;
        links.push(json!({"conversationId":room.id, "messageId":msg.id, "name":sender.name}));
        sent.push((room, msg));
    }
    let meta = story.meta.get_or_insert_with(|| json!({}));
    meta["phoneDeliveries"] = json!(links);
    conversation::update_message_meta(db, &story.id, meta.clone()).await?;
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(kind: &str, id: &str, name: &str) -> Invitee {
        Invitee {
            kind: kind.into(),
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn senders_resolve_by_exact_unique_name_or_the_primary_character() {
        let people = [
            who("character", "c1", "민준"),
            who("cast", "k1", "지훈"),
            who("cast", "k2", "Mina"),
            who("cast", "k3", "mina "),
        ];
        assert_eq!(resolve(&people, Some(" 지훈"), "c1").map(|p| p.id.as_str()), Some("k1"));
        assert_eq!(resolve(&people, None, "c1").map(|p| p.id.as_str()), Some("c1"));
        // Ambiguous or unknown names stay in the story.
        assert!(resolve(&people, Some("MINA"), "c1").is_none());
        assert!(resolve(&people, Some("서연"), "c1").is_none());
        // With only one cast member, an unnamed text belongs to that member.
        let solo = [who("cast", "k1", "지훈")];
        assert_eq!(resolve(&solo, None, "c1").map(|p| p.id.as_str()), Some("k1"));
        assert!(resolve(&people[1..], None, "c1").is_none());
    }
}
