use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{Error, ProviderProfile, Result, Store};

#[derive(Debug, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorySettings {
    pub profile: Option<String>,
    pub model: Option<String>,
    pub preset: Option<String>,
    pub persona: String,
    pub lorebooks: Vec<String>,
    pub memo: String,
    pub author_note: String,
    pub author_note_depth: u32,
    pub locks: StoryLocks,
}

#[derive(Debug, PartialEq, Serialize, specta::Type)]
pub struct StoryLocks {
    pub profile: bool,
    pub model: bool,
    pub preset: bool,
    pub persona: bool,
}

#[derive(Default, Deserialize, specta::Type)]
#[serde(default, deny_unknown_fields)]
pub struct StoryLocksPatch {
    pub profile: Option<bool>,
    pub model: Option<bool>,
    pub preset: Option<bool>,
    pub persona: Option<bool>,
}

// A missing field leaves its lock alone. Explicit null, like "", releases it.
fn selection<'de, D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(Some(Option::<String>::deserialize(de)?.unwrap_or_default()))
}

#[derive(Default, Deserialize, specta::Type)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct StorySettingsPatch {
    #[serde(deserialize_with = "selection")]
    #[specta(type = Option<String>)]
    pub profile: Option<String>,
    #[serde(deserialize_with = "selection")]
    #[specta(type = Option<String>)]
    pub model: Option<String>,
    #[serde(deserialize_with = "selection")]
    #[specta(type = Option<String>)]
    pub preset: Option<String>,
    #[serde(deserialize_with = "selection")]
    #[specta(type = Option<String>)]
    pub persona: Option<String>,
    pub lorebooks: Option<Vec<String>>,
    pub memo: Option<String>,
    pub author_note: Option<String>,
    pub author_note_depth: Option<u32>,
    pub locks: Option<StoryLocksPatch>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrokenRef {
    pub kind: String,
    pub id: String,
}

pub struct SceneDefaults {
    pub profile: Option<ProviderProfile>,
    pub preset: Option<String>,
    pub broken: Vec<BrokenRef>,
}

fn id(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

impl Store {
    pub fn default_persona(&self) -> Result<Option<String>> {
        let root = self.app_setting()?.unwrap_or_default();
        Ok(self
            .0
            .query_row(
                "SELECT id FROM person WHERE kind='persona' AND deleted_at IS NULL AND purged = 0
             ORDER BY id=?1 DESC, coalesce(json_extract(meta,'$.isSystemDefault'),0) DESC, name,id LIMIT 1",
                [id(&root["app"]["selectedPersonaId"])],
                |r| r.get(0),
            )
            .optional()?)
    }

    fn story_meta(&self, story: &str) -> Result<Value> {
        self.0
            .query_row("SELECT meta FROM story WHERE id=? AND deleted=0 AND purged=0", [story], |r| r.get(0))
            .optional()?
            .ok_or(Error::MissingStory)
    }

    pub fn story_settings(&self, story: &str) -> Result<StorySettings> {
        self.read_settings(&self.story_meta(story)?)
    }

    fn read_settings(&self, meta: &Value) -> Result<StorySettings> {
        let persona = id(&meta["persona"]);
        Ok(StorySettings {
            profile: id(&meta["profile"]).map(str::to_owned),
            model: id(&meta["model"]).map(str::to_owned),
            preset: id(&meta["preset"]).map(str::to_owned),
            persona: match persona {
                Some(value) => value.to_owned(),
                None => self.default_persona()?.ok_or(Error::InvalidPresence)?,
            },
            lorebooks: meta["lorebooks"].as_array().into_iter().flatten().filter_map(id).map(str::to_owned).collect(),
            memo: meta["memo"].as_str().unwrap_or_default().to_owned(),
            author_note: meta["authorNote"].as_str().unwrap_or_default().to_owned(),
            author_note_depth: meta["authorNoteDepth"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(4),
            locks: StoryLocks {
                profile: id(&meta["profile"]).is_some(),
                model: id(&meta["model"]).is_some(),
                preset: id(&meta["preset"]).is_some(),
                persona: persona.is_some(),
            },
        })
    }

    pub fn scene_defaults(&self, story: &str) -> Result<SceneDefaults> {
        self.resolve_defaults(&self.story_meta(story)?)
    }

    fn resolve_defaults(&self, meta: &Value) -> Result<SceneDefaults> {
        let root = self.app_setting()?.unwrap_or_default();
        let app = &root["app"];
        let mut broken = Vec::new();

        let mut profile = None;
        if let Some(key) = id(&meta["profile"]) {
            if let Some(found) = self.profile(key)? {
                profile = Some(found);
            } else {
                broken.push(BrokenRef {
                    kind: "profile".into(),
                    id: key.to_owned(),
                });
            }
        }
        if profile.is_none() {
            if let Some(key) = id(&app["selectedApiProfile"]) {
                profile = self.profile(key)?;
            }
        }
        if profile.is_none() {
            profile = self.list_profiles()?.into_iter().find(|p| p.is_default);
        }
        if let (Some(p), Some(model)) = (&mut profile, id(&meta["model"]).or_else(|| id(&app["selectedModel"]))) {
            p.model = model.to_owned();
        }

        let host = id(&meta["people"][0]).map(|key| self.person(key)).transpose()?.flatten();
        let mut preset = None;
        if let Some(key) = id(&meta["preset"]) {
            if self.check_library_id("preset", key).is_ok() {
                preset = Some(key.to_owned());
            } else {
                broken.push(BrokenRef {
                    kind: "preset".into(),
                    id: key.to_owned(),
                });
            }
        }
        if preset.is_none() {
            for candidate in [host.as_ref().and_then(|p| id(&p.meta["defaultPromptPresetId"])), id(&app["selectedPreset"])]
                .into_iter()
                .flatten()
            {
                if self.check_library_id("preset", candidate).is_ok() {
                    preset = Some(candidate.to_owned());
                    break;
                }
            }
        }

        Ok(SceneDefaults { profile, preset, broken })
    }

    fn check_library_id(&self, kind: &'static str, key: &str) -> Result<()> {
        if !self
            .0
            .query_row("SELECT EXISTS(SELECT 1 FROM library WHERE kind=? AND id=?)", [kind, key], |r| {
                r.get::<_, bool>(0)
            })?
        {
            return Err(Error::InvalidSetting(kind));
        }
        Ok(())
    }

    pub fn update_story_settings(&mut self, story: &str, patch: StorySettingsPatch) -> Result<StorySettings> {
        let mut meta = self.story_meta(story)?;
        let locks = patch.locks.unwrap_or_default();
        for (key, value, lock) in [
            ("profile", patch.profile, locks.profile),
            ("model", patch.model, locks.model),
            ("preset", patch.preset, locks.preset),
            ("persona", patch.persona, locks.persona),
        ] {
            if lock == Some(false) {
                meta[key] = Value::Null;
            } else if let Some(v) = value {
                meta[key] = json!(Some(v.trim()).filter(|v| !v.is_empty()));
            }
        }
        if [locks.profile, locks.model, locks.preset, locks.persona].contains(&Some(true)) {
            let resolved = self.resolve_defaults(&meta)?;
            let profile = resolved.profile.as_ref();
            let effective = self.read_settings(&meta)?;
            for (key, lock, value) in [
                ("profile", locks.profile, profile.map(|p| &p.id)),
                ("model", locks.model, profile.map(|p| &p.model)),
                ("preset", locks.preset, resolved.preset.as_ref()),
                ("persona", locks.persona, Some(&effective.persona)),
            ] {
                if lock == Some(true) && id(&meta[key]).is_none() {
                    meta[key] = json!(value.filter(|v| !v.is_empty()).ok_or(Error::InvalidSetting(key))?);
                }
            }
        }
        if let Some(key) = id(&meta["profile"]) {
            if self.profile(key)?.is_none() {
                return Err(Error::InvalidSetting("profile"));
            }
        }
        if let Some(key) = id(&meta["preset"]) {
            self.check_library_id("preset", key)?;
        }
        if let Some(key) = id(&meta["persona"]) {
            if !self.person(key)?.is_some_and(|p| p.kind == "persona") {
                return Err(Error::InvalidSetting("persona"));
            }
        }
        if let Some(books) = patch.lorebooks {
            let mut unique = Vec::new();
            for book in books {
                self.check_library_id("lorebook", &book)?;
                if !unique.contains(&book) {
                    unique.push(book);
                }
            }
            meta["lorebooks"] = json!(unique);
        }
        if let Some(value) = patch.memo {
            meta["memo"] = json!(value);
        }
        if let Some(value) = patch.author_note {
            meta["authorNote"] = json!(value);
        }
        if let Some(depth) = patch.author_note_depth {
            meta["authorNoteDepth"] = json!(depth);
        }
        let result = self.read_settings(&meta)?;
        self.0.execute("UPDATE story SET meta=? WHERE id=? AND deleted=0", params![meta, story])?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
