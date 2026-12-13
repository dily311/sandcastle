use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;
use story::{NewEvent, Store};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AddedImage {
    pub seq: String,
    pub path: String,
    pub mime: String,
}

pub fn avatars_dir(root: &Path) -> PathBuf {
    root.join("characters").join("avatars")
}

pub fn save_webp(dir: &Path, id: &str, image: &image::DynamicImage) -> image::ImageResult<String> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{id}.webp"));
    image.save(&path)?;
    Ok(path.to_string_lossy().into_owned())
}

pub fn append(
    store: &mut Store,
    images_dir: &Path,
    story_id: &str,
    after_seq: Option<i64>,
    file_name: &str,
    bytes: &[u8],
    at: &str,
) -> Result<AddedImage, Box<dyn std::error::Error>> {
    if !valid_story_id(story_id) {
        return Err("Invalid story ID".into());
    }
    if let Some(seq) = after_seq {
        if !store.line(story_id)?.iter().any(|event| event.seq == seq) {
            return Err("Unknown event sequence".into());
        }
    }
    let info = store.story_info(story_id)?.ok_or("Unknown story")?;
    let mut audience = store.scene_people(&info)?;
    let persona = info.persona.ok_or("Story has no persona")?;
    let (extension, mime) = image_type(file_name).ok_or("Unsupported image type")?;
    let directory = images_dir.join(story_id);
    std::fs::create_dir_all(&directory)?;
    let file = directory.join(format!("{}.{}", uuid::Uuid::new_v4(), extension));
    std::fs::write(&file, bytes)?;
    let relative_path = format!("images/{}/{}", story_id, file.file_name().unwrap().to_string_lossy());
    if !audience.contains(&persona) {
        audience.push(persona.clone());
    }
    let audience: Vec<&str> = audience.iter().map(String::as_str).collect();
    let event = NewEvent::new(at, "scene", "image", "", &audience).actor(&persona);
    let mut event = event;
    event.meta = json!({"path": relative_path, "mime": mime});
    match store.append(story_id, event) {
        Ok(seq) => Ok(AddedImage {
            seq: seq.to_string(),
            path: file.to_string_lossy().into_owned(),
            mime: mime.to_owned(),
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&file);
            Err(Box::new(error))
        }
    }
}

pub fn path_for(images_dir: &Path, story_id: &str, relative_path: &str) -> Option<PathBuf> {
    if !valid_story_id(story_id) {
        return None;
    }
    let prefix = format!("images/{story_id}/");
    let file_name = relative_path.strip_prefix(&prefix)?;
    if file_name.is_empty() || Path::new(file_name).components().count() != 1 {
        return None;
    }
    Some(images_dir.join(story_id).join(file_name))
}

fn valid_story_id(story_id: &str) -> bool {
    !story_id.is_empty() && story_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn image_type(file_name: &str) -> Option<(&'static str, &'static str)> {
    match Path::new(file_name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some(("png", "image/png")),
        "jpg" | "jpeg" => Some(("jpg", "image/jpeg")),
        "webp" => Some(("webp", "image/webp")),
        "gif" => Some(("gif", "image/gif")),
        "avif" => Some(("avif", "image/avif")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use story::StoryInfo;

    fn store() -> Store {
        let mut db = Store::in_memory().unwrap();
        db.add_person("me", "persona", "Me").unwrap();
        db.add_person("yuna", "character", "Yuna").unwrap();
        db.create_scene_story(
            &StoryInfo {
                pinned: false,
                id: "story".into(),
                title: "Story".into(),
                persona: Some("me".into()),
                people: vec!["yuna".into()],
                preset: None,
                profile: None,
            },
            "2026-12-01T12:00:00Z",
        )
        .unwrap();
        db
    }

    #[test]
    fn image_file_and_scene_event_are_written_for_everyone() {
        let temp = tempfile::tempdir().unwrap();
        let mut db = store();
        let image = append(&mut db, temp.path(), "story", None, "picture.PNG", b"pixels", "2026-12-01T12:00:00Z").unwrap();
        assert_eq!(std::fs::read(&image.path).unwrap(), b"pixels");
        let event = db.line("story").unwrap().pop().unwrap();
        assert_eq!(event.kind, "image");
        assert_eq!(event.actor.as_deref(), Some("me"));
        assert_eq!(event.meta["mime"], "image/png");
        assert!(db.view("story", &["me", "yuna"]).unwrap().iter().any(|e| e.seq.to_string() == image.seq));
        assert!(path_for(temp.path(), "story", event.meta["path"].as_str().unwrap()).is_some());
    }

    #[test]
    fn illustration_uses_scene_presence_and_stays_in_the_story_folder() {
        let temp = tempfile::tempdir().unwrap();
        let mut db = store();
        let at = "2026-12-01T12:00:00Z";
        db.add_person("minji", "cast", "Minji").unwrap();
        let mut info = db.story_info("story").unwrap().unwrap();
        info.id = "book".into();
        info.people.push("minji".into());
        db.create_scene_story(&info, at).unwrap();
        db.set_presence("book", &[], at).unwrap();
        let images = temp.path().join("images");
        let image = append(&mut db, &images, "book", None, "scene.png", b"image", at).unwrap();
        assert_eq!(Path::new(&image.path).parent(), Some(images.join("book").as_path()));
        assert!(db.view("book", &["me", "yuna"]).unwrap().iter().any(|e| e.kind == "image"));
        assert!(!db.view("book", &["minji"]).unwrap().iter().any(|e| e.kind == "image"));
    }

    #[test]
    fn appended_file_is_removed_when_event_append_fails() {
        let temp = tempfile::tempdir().unwrap();
        let mut db = store();
        assert!(append(&mut db, temp.path(), "story", None, "picture.png", b"pixels", "invalid time").is_err());
        let story_dir = temp.path().join("story");
        assert_eq!(std::fs::read_dir(story_dir).unwrap().count(), 0);
        assert!(db.line("story").unwrap().is_empty());
    }
}
