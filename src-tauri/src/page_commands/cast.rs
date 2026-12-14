use super::*;
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMember {
    pub id: String,
    pub character_id: Option<String>,
    pub conversation_id: Option<String>,
    pub name: String,
    pub description: String,
    pub avatar: Option<String>,
    pub avatar_fit: Option<String>,
    pub color: Option<String>,
    pub status: String,
    pub always_active: bool,
    pub keys: Vec<String>,
    pub aliases: Vec<String>,
    pub enabled: bool,
    #[specta(type = specta_typescript::Number)]
    pub sort_order: i64,
    #[specta(type = specta_typescript::Number)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMemberInput {
    #[serde(default)]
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
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RoomCastMember {
    #[serde(flatten)]
    pub member: CastMember,
    pub off_here: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RoomCast {
    pub enabled: bool,
    pub members: Vec<RoomCastMember>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CastCandidate {
    pub id: String,
    pub book_id: String,
    pub book_name: String,
    pub name: String,
    pub category: String,
    pub keys: Vec<String>,
    pub content: String,
    pub constant: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum CastSourceAction {
    Keep,
    Disable,
    Delete,
}

fn member(p: Person) -> CastMember {
    CastMember {
        id: p.id,
        character_id: string(&p.meta, "host"),
        conversation_id: None,
        name: p.name,
        description: string(&p.card, "description").unwrap_or_default(),
        avatar: string(&p.meta, "avatar"),
        avatar_fit: string(&p.meta, "avatarFit"),
        color: string(&p.meta, "color"),
        status: string(&p.meta, "status").unwrap_or_default(),
        always_active: p.meta["alwaysActive"] == true,
        keys: strings(&p.meta, "keys"),
        aliases: strings(&p.meta, "aliases"),
        enabled: p.meta["enabled"] != false,
        sort_order: p.meta["sortOrder"].as_i64().unwrap_or_default(),
        updated_at: p.meta["updatedAt"].as_i64().unwrap_or_default(),
    }
}

fn list(db: &Store, host: &str) -> Result<Vec<CastMember>> {
    let mut members: Vec<_> = db
        .list_people()
        .map_err(internal)?
        .into_iter()
        .filter(|p| p.kind == "cast" && p.meta["host"] == host)
        .map(member)
        .collect();
    members.sort_by_key(|m| m.sort_order);
    Ok(members)
}

fn next_order(db: &Store, host: &str) -> Result<i64> {
    Ok(list(db, host)?.last().map_or(0, |m| m.sort_order + 1))
}

fn story_info(db: &Store, story: &str) -> Result<story::StoryInfo> {
    db.story_info(story).map_err(internal)?.ok_or_else(|| validation("Unknown story"))
}

fn owner(db: &Store, character: Option<&str>, story: Option<&str>) -> Result<String> {
    let id = match (character.filter(|s| !s.is_empty()), story.filter(|s| !s.is_empty())) {
        (Some(id), None) => id.to_owned(),
        (None, Some(id)) => story_info(db, id)?.people.into_iter().next().ok_or_else(|| validation("Story has no host"))?,
        _ => return Err(validation("Choose a single cast owner")),
    };
    Ok(current_person(db, &id, "character")?.id)
}

fn clean_keys(keys: Vec<String>) -> Vec<String> {
    keys.into_iter().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect()
}

fn cast_person(input: CastMemberInput, host: &str, order: i64) -> Person {
    Person {
        id: input.id.filter(|s| !s.is_empty()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        kind: "cast".into(),
        card: json!({"name":input.name,"description":input.description.trim()}),
        name: input.name,
        meta: json!({"host":host, "avatar":input.avatar,"avatarFit":input.avatar_fit,"color":input.color,
            "status":input.status.trim(),"alwaysActive":input.always_active,"keys":clean_keys(input.keys),
            "aliases":clean_keys(input.aliases),"enabled":input.enabled,"sortOrder":order,"updatedAt":now()}),
    }
}

fn save_members(db: &mut Store, members: &[Person], books: &[LibraryItem], story: Option<&str>) -> Result<()> {
    let previous = story.map(|id| db.get_presence(id)).transpose().map_err(internal)?;
    db.save_cast(members, books, story).map_err(internal)?;
    if let (Some(story), Some(present)) = (story, previous) {
        db.set_presence(story, &present, &chrono::Utc::now().to_rfc3339()).map_err(internal)?;
    }
    Ok(())
}

fn upsert(db: &mut Store, root: &Path, mut input: CastMemberInput) -> Result<CastMember> {
    if input.name.trim().is_empty() || input.name.contains(['|', ':', '：', '<', '>', '\n']) {
        return Err(validation("Invalid cast name"));
    }
    input.name = input.name.split_whitespace().collect::<Vec<_>>().join(" ");
    let (host, order, old, story) = if let Some(id) = input.id.as_deref().filter(|id| !id.is_empty()) {
        let original = member(current_person(db, id, "cast")?);
        (
            original.character_id.ok_or_else(|| validation("Missing host"))?,
            original.sort_order,
            original.avatar,
            None,
        )
    } else {
        let story = input.conversation_id.take().filter(|id| !id.is_empty());
        let host = owner(db, input.character_id.as_deref(), story.as_deref())?;
        let order = next_order(db, &host)?;
        (host, order, None, story)
    };
    input.avatar = input.avatar.filter(|s| !s.is_empty());
    let mut p = cast_person(input, &host, order);
    copy_input_avatar(&mut p, root, old.as_deref())?;
    save_members(db, std::slice::from_ref(&p), &[], story.as_deref())?;
    if let Some(old) = old {
        remove_unused_media(db, &avatars_dir(root), &old)?;
    }
    Ok(member(p))
}

#[tauri::command]
#[specta::specta]
pub fn list_character_cast(state: State<'_, AppState>, character_id: String) -> Result<Vec<CastMember>> {
    let db = state.db.lock().map_err(internal)?;
    list(&db, &character_id)
}

#[tauri::command]
#[specta::specta]
pub fn get_cast_member(state: State<'_, AppState>, id: String) -> Result<CastMember> {
    let db = state.db.lock().map_err(internal)?;
    current_person(&db, &id, "cast").map(member)
}

#[tauri::command]
#[specta::specta]
pub fn upsert_cast_member(state: State<'_, AppState>, input: CastMemberInput) -> Result<CastMember> {
    let mut db = state.db.lock().map_err(internal)?;
    upsert(&mut db, &state.app_data, input)
}

#[tauri::command]
#[specta::specta]
pub fn reorder_cast_members(state: State<'_, AppState>, ids: Vec<String>) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let mut people = Vec::new();
    let mut hosts = HashSet::new();
    let mut seen = HashSet::new();
    for (i, id) in ids.iter().enumerate() {
        let mut p = current_person(&db, id, "cast")?;
        hosts.insert(string(&p.meta, "host"));
        if hosts.len() != 1 || !seen.insert(id) {
            return Err(validation("Expected unique members of one cast"));
        }
        p.meta["sortOrder"] = json!(i);
        p.meta["updatedAt"] = json!(now());
        people.push(p);
    }
    db.save_cast(&people, &[], None).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn delete_cast_member(state: State<'_, AppState>, id: String) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    delete_person_with_files(&mut db, &state.app_data, &id, "cast").map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub fn count_cast_phone_chats(state: State<'_, AppState>, id: String) -> Result<u32> {
    let db = state.db.lock().map_err(internal)?;
    current_person(&db, &id, "cast")?;
    // Deleting a person never deletes any story or phone history.
    Ok(0)
}

#[tauri::command]
#[specta::specta]
pub fn copy_cast_to_character(state: State<'_, AppState>, cast_member_id: String) -> Result<Character> {
    let mut db = state.db.lock().map_err(internal)?;
    let p = copy_person(&mut db, &state.app_data, &cast_member_id, "cast", "character")?;
    character_from(&db, p)
}

#[tauri::command]
#[specta::specta]
pub fn copy_character_to_cast(state: State<'_, AppState>, character_id: String, owner_character_id: String) -> Result<CastMember> {
    let mut db = state.db.lock().map_err(internal)?;
    let p = character_from(&db, current_person(&db, &character_id, "character")?)?;
    let input = CastMemberInput {
        id: None,
        character_id: Some(owner_character_id),
        conversation_id: None,
        name: p.name,
        description: p.description,
        avatar: p.avatar,
        avatar_fit: p.avatar_fit.map(|fit| json!(fit).to_string()),
        color: p.color,
        status: String::new(),
        always_active: false,
        keys: vec![],
        aliases: vec![],
        enabled: true,
    };
    upsert(&mut db, &state.app_data, input)
}

fn room_members(db: &Store, info: &story::StoryInfo) -> Result<Vec<CastMember>> {
    let mut result = vec![];
    for id in &info.people {
        if let Some(person) = db.person(id).map_err(internal)?.filter(|p| p.kind == "cast") {
            result.push(member(person));
        }
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn get_room_cast(state: State<'_, AppState>, conversation_id: String) -> Result<RoomCast> {
    let db = state.db.lock().map_err(internal)?;
    let info = story_info(&db, &conversation_id)?;
    let present = db.scene_people(&info).map_err(internal)?;
    let members: Vec<_> = room_members(&db, &info)?
        .into_iter()
        .map(|member| RoomCastMember {
            off_here: !present.contains(&member.id),
            member,
        })
        .collect();
    Ok(RoomCast {
        enabled: members.iter().any(|m| !m.off_here),
        members,
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_room_cast_off(state: State<'_, AppState>, conversation_id: String, cast_member_id: String, off: bool) -> Result<()> {
    let mut db = state.db.lock().map_err(internal)?;
    let info = story_info(&db, &conversation_id)?;
    current_person(&db, &cast_member_id, "cast")?;
    if !info.people.contains(&cast_member_id) {
        return Err(validation("Cast member is not in this story"));
    }
    let mut present = db.scene_people(&info).map_err(internal)?;
    present.retain(|id| id != &cast_member_id);
    if !off {
        present.push(cast_member_id);
    }
    db.set_presence(&conversation_id, &present, &chrono::Utc::now().to_rfc3339()).map_err(internal)
}

#[tauri::command]
#[specta::specta]
pub fn list_room_phone_cast(state: State<'_, AppState>, conversation_id: String) -> Result<Vec<CastMember>> {
    let db = state.db.lock().map_err(internal)?;
    let info = story_info(&db, &conversation_id)?;
    Ok(room_members(&db, &info)?.into_iter().filter(|m| m.enabled).collect())
}

fn candidate_name(comment: &str, keys: &[String]) -> String {
    let raw = if comment.trim().is_empty() {
        keys.first().map_or("", String::as_str)
    } else {
        comment
    };
    raw.replace(['|', ':', '：', '<', '>'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(24)
        .collect()
}

fn candidates(db: &Store, host: &str, story: Option<&str>) -> Result<Vec<CastCandidate>> {
    let mut ids = linked_books(&current_person(db, host, "character")?.meta);
    if let Some(story) = story {
        if let Some(persona) = story_info(db, story)?.persona {
            ids.extend(linked_books(&current_person(db, &persona, "persona")?.meta));
        }
    }
    let mut out = vec![];
    for book in db.list_library(Some("lorebook")).map_err(internal)?.into_iter().filter(|b| ids.contains(&b.id)) {
        let mut rows = book_entries(&book.id, &book.data);
        rows.sort_by(|a, b| b.priority.total_cmp(&a.priority));
        out.extend(rows.into_iter().map(|e| CastCandidate {
            id: e.id,
            book_id: e.book_id,
            book_name: book.name.clone(),
            name: candidate_name(&e.comment, &e.keys),
            category: e.category,
            keys: e.keys,
            content: e.content,
            constant: e.constant,
            enabled: e.enabled,
        }));
    }
    Ok(out)
}

#[tauri::command]
#[specta::specta]
pub fn list_cast_candidates(state: State<'_, AppState>, character_id: Option<String>, conversation_id: Option<String>) -> Result<Vec<CastCandidate>> {
    let db = state.db.lock().map_err(internal)?;
    let host = owner(&db, character_id.as_deref(), conversation_id.as_deref())?;
    candidates(&db, &host, conversation_id.as_deref())
}

fn import(db: &mut Store, host: &str, story: Option<&str>, ids: &[String], action: CastSourceAction) -> Result<Vec<CastMember>> {
    let rows = candidates(db, host, story)?;
    let mut people = vec![];
    let mut selected = HashSet::new();
    let mut books = HashSet::new();
    let order = next_order(db, host)?;
    for id in ids {
        let e = rows.iter().find(|e| &e.id == id).ok_or_else(|| validation("Unknown entry for this cast"))?;
        if e.name.is_empty() || !selected.insert(id.as_str()) {
            continue;
        }
        let keys = if e.keys.len() == 1 && e.keys[0].trim() == e.name {
            vec![]
        } else {
            e.keys.clone()
        };
        let input = CastMemberInput {
            id: None,
            character_id: Some(host.into()),
            conversation_id: None,
            name: e.name.clone(),
            description: e.content.clone(),
            avatar: None,
            avatar_fit: None,
            color: None,
            status: String::new(),
            always_active: e.constant,
            keys,
            aliases: vec![],
            enabled: true,
        };
        people.push(cast_person(input, host, order + people.len() as i64));
        if action != CastSourceAction::Keep {
            books.insert(&e.book_id);
        }
    }
    let mut changed = vec![];
    for id in books {
        let mut book = book_item(db, id)?;
        let entries = book.data["entries"].as_array_mut().ok_or_else(|| validation("Invalid lorebook entries"))?;
        for (index, entry) in entries.iter_mut().enumerate() {
            if !entry["id"].is_string() {
                entry["id"] = json!(format!("{id}-{index}"));
            }
        }
        entries.retain_mut(|entry| {
            if selected.contains(entry["id"].as_str().unwrap_or_default()) {
                if action == CastSourceAction::Delete {
                    return false;
                }
                entry["enabled"] = json!(false);
            }
            true
        });
        book.data["_updatedAt"] = json!(now());
        changed.push(book);
    }
    save_members(db, &people, &changed, story)?;
    Ok(people.into_iter().map(member).collect())
}

#[tauri::command]
#[specta::specta]
pub fn import_cast_from_lorebook(
    state: State<'_, AppState>,
    character_id: Option<String>,
    conversation_id: Option<String>,
    entry_ids: Vec<String>,
    source: CastSourceAction,
) -> Result<Vec<CastMember>> {
    let mut db = state.db.lock().map_err(internal)?;
    let host = owner(&db, character_id.as_deref(), conversation_id.as_deref())?;
    import(&mut db, &host, conversation_id.as_deref(), &entry_ids, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Store {
        let mut db = Store::in_memory().unwrap();
        db.add_person("me", "persona", "Me").unwrap();
        db.add_person("host", "character", "Host").unwrap();
        db.add_person("other", "character", "Other").unwrap();
        set_system_default_persona_for_store(&mut db, "me").unwrap();
        db
    }

    #[test]
    fn manual_cast_is_host_owned_and_story_uses_default_persona() {
        let mut db = setup();
        let root = tempfile::tempdir().unwrap();
        let src = root.path().join("face.PNG");
        fs::write(&src, b"face").unwrap();
        let input = serde_json::from_value(json!({"name":" Yuna ","characterId":"host","avatar":src,"aliases":["Y"]})).unwrap();
        let member = upsert(&mut db, root.path(), input).unwrap();
        assert!(member.enabled);
        assert_eq!(member.name, "Yuna");
        let avatar = Path::new(member.avatar.as_deref().unwrap());
        assert_eq!(avatar.parent(), Some(avatars_dir(root.path()).as_path()));
        assert!(avatar.file_name().unwrap().to_string_lossy().starts_with("cast-"));
        assert_eq!(fs::read(avatar).unwrap(), b"face");
        let p = db.person(&member.id).unwrap().unwrap();
        assert_eq!(p.kind, "cast");
        assert_eq!(p.meta["host"], "host");
        let mut edit = serde_json::to_value(&member).unwrap();
        edit["characterId"] = json!("other");
        edit["enabled"] = json!(false);
        let saved = upsert(&mut db, root.path(), serde_json::from_value(edit).unwrap()).unwrap();
        assert_eq!(saved.avatar, member.avatar);
        assert_eq!(saved.character_id.as_deref(), Some("host"));
        assert!(list(&db, "other").unwrap().is_empty());
        let story = crate::commands::create_story_for_store(&mut db, "Story".into(), String::new(), vec!["host".into()], None, None).unwrap();
        assert_eq!(story.persona.as_deref(), Some("me"));
        assert_eq!(story.people, ["host", &member.id]);
        assert_eq!(db.get_presence(&story.id).unwrap(), ["host", &member.id]);
        let trashed = db.trash_person(&member.id, false).unwrap();
        db.purge(&trashed.id).unwrap();
        assert!(db.person(&member.id).unwrap().is_some(), "참조된 출연진은 묘비로 남아 FK를 지킨다");
    }

    #[test]
    fn adding_someone_to_the_roster_does_not_bring_them_into_the_scene() {
        let mut db = setup();
        let root = tempfile::tempdir().unwrap();
        let story = crate::commands::create_story_for_store(&mut db, "Story".into(), "me".into(), vec!["host".into()], None, None).unwrap();
        let input = serde_json::from_value(json!({"conversationId":story.id,"name":"Minji"})).unwrap();
        let added = upsert(&mut db, root.path(), input).unwrap();
        assert_eq!(added.character_id.as_deref(), Some("host"));
        assert!(story_info(&db, &story.id).unwrap().people.contains(&added.id));
        assert_eq!(db.get_presence(&story.id).unwrap(), ["host"]);
        db.set_presence(&story.id, std::slice::from_ref(&added.id), &chrono::Utc::now().to_rfc3339())
            .unwrap();
        assert_eq!(db.get_presence(&story.id).unwrap(), ["host", &added.id]);
    }

    #[test]
    fn cast_import_is_scoped_and_applies_source_choices_to_the_selected_entries_only() {
        for action in [CastSourceAction::Keep, CastSourceAction::Disable, CastSourceAction::Delete] {
            let mut db = setup();
            let root = tempfile::tempdir().unwrap();
            let card = json!({"spec":"chara_card_v2","spec_version":"2.0","data":{"name":"Cafe","description":"Host","character_book":{
            "name":"Customers","entries":[
                {"comment":"Yuna: Lee","keys":["Yuna","Y"],"constant":true,"content":" First ","extensions":{"sandcastle_category":"캐릭터"}},
                {"keys":["Minji"],"content":"Second","enabled":false},
                {"keys":["untouched"],"content":"Third"}
            ]}}});
            let host = crate::service::import::import_file(&mut db, root.path(), "card.json", card.to_string().as_bytes())
                .unwrap()
                .id;
            let rows = candidates(&db, &host, None).unwrap();
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[0].category, "캐릭터");
            assert_eq!(rows[0].name, "Yuna Lee");
            assert!(!rows[1].enabled);
            let ids = [rows[0].id.clone(), rows[1].id.clone()];
            assert!(import(&mut db, "other", None, &ids, action).is_err());
            let added = import(&mut db, &host, None, &ids, action).unwrap();
            assert_eq!(added.len(), 2);
            assert_eq!(added[0].description, "First");
            assert!(added[0].always_active);
            assert_eq!(added[0].keys, ["Yuna", "Y"]);
            assert_eq!(added[1].name, "Minji");
            assert!(added[1].keys.is_empty());
            assert_eq!(list(&db, &host).unwrap().len(), 2);
            let after = candidates(&db, &host, None).unwrap();
            assert_eq!(after.last().unwrap().id, rows[2].id);
            assert!(after.last().unwrap().enabled);
            match action {
                CastSourceAction::Keep => assert!(after[0].enabled),
                CastSourceAction::Disable => assert!(!after[0].enabled),
                CastSourceAction::Delete => assert_eq!(after.len(), 1),
            }
        }
    }
}
