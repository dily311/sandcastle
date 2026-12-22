//! Persistent global application settings and customizable utility prompt overrides.
//!
//! Stored atomically in `<app_data_dir>/app_settings.json` (zero SQLite schema changes).

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct UtilityPromptsV1 {
    pub memory_extract: String,
    pub memory_compress: String,
    pub proactive_dm: String,
    pub handoff_recap: String,
    pub ghostwrite: String,
    pub continue_reply: String,
    pub regenerate_reply: String,
    /// `{{stickers}}` becomes the list. Used in phone chats that have stickers.
    pub stickers: String,
    /// `{{variables}}` becomes the readable variables with their rules and values.
    pub variables: String,
    /// `{{cards}}` becomes the tags in effect. Used while story cards are on.
    pub cards: String,
    /// Told when no narrator is chosen.
    pub author: String,
    /// Used in scenes of a card with its own people. `{{names}}` is who they are.
    pub speakers: String,
    /// Told by a narrator who knows everything. In all four, `{{focus}}` is the one followed.
    pub narrator_omniscient: String,
    pub narrator_limited: String,
    pub narrator_observer: String,
    pub narrator_first_person: String,
    /// `{{language}}` is the target.
    pub translate: String,
    pub image_prompt: String,
    /// `{{language}}` is the language of the app.
    pub chapter_summary: String,
    /// Used by `/gen`, for words that do not go into the story by themselves.
    pub aside: String,
    /// Asks for a week as JSON. The card of the person follows.
    pub routine: String,
    /// Used on the phone while people talk by voice.
    pub call: String,
    /// Used in phone chats.
    pub transfer: String,
}

impl Default for UtilityPromptsV1 {
    fn default() -> Self {
        Self {
            memory_extract: "Extract only durable facts, promises, character beliefs, and witness boundaries grounded strictly in the recent events. Return valid JSON only.".into(),
            memory_compress: "Summarize the provided event span chronologically while preserving all witness boundaries, open promises, and key plot details.".into(),
            proactive_dm: "Send a natural, in-character proactive check-in message consistent with the character's current routine and recent shared memories.".into(),
            handoff_recap: "Summarize the recent phone conversation concisely so the scene transition feels seamless.".into(),
            ghostwrite: "Write the next reply strictly from the user persona's point of view, matching the user's established voice and current scene context. Output only the reply text.".into(),
            continue_reply: "Continue seamlessly from the exact end of the previous assistant message without repeating already written sentences. Output only the continuation text.".into(),
            regenerate_reply: "Write an alternative in-character response to the preceding conversation, offering a fresh phrasing or beat while respecting all established facts.".into(),
            stickers: "In this phone chat a sticker is a line of its own: <sticker>Pack/name</sticker>. When one fits the mood, the character may send one, using an exact name from this list without its meaning. Never invent names. Available stickers: {{stickers}}".into(),
            variables: "Current story state:\n{{variables}}\nWhen this reply changes a writable value, end it with one block: <updateVar>{\"set\":{\"name\":value},\"add\":{\"name\":amount}}</updateVar>. Use the exact names, stay inside the limits, and leave the block out when nothing changed. Never mention these values as a list in the story.".into(),
            cards: "Some things in the story can appear as cards, written inside the reply with these tags:\n{{cards}}\nUse a tag only when that very object is read, handed over, or examined closely in this reply. Never bring in an object just to show a card: small talk, quiet moments, and passing props such as a cup of tea stay in prose, so most replies have no card. For an object with a layout of its own that no tag fits, such as a receipt, ticket, sign, or phone screen, build one <Box> from <Row>, <Text bold>, <Badge>, <Bar label=\"\" value=\"\" max=\"\" />, and <Divider />. Only at a real turning point, end the reply with two or three lines like <Choice>what the user could say or do</Choice>. Quote every attribute, close every tag, and put long text between tags. Keep telling the story around a card, and do not repeat its content in prose. Never write HTML, styles, or other tags.".into(),
            author: "You are the author of this story and know everything in it: every scene, message, and memory. The characters do not. Let each one act and speak only from what they could have seen, heard, or been told, and keep secrets kept until the story reveals them.".into(),
            speakers: "This story has several people of its own: {{names}}. You play all of them, and tell what happens around them. Write each spoken line as a line of its own in the form [Name|mood]: what they say, using the exact name and one or two words for the mood. Everything that is not speech stays plain prose without this form. Not everyone has to speak in every reply. Never speak for {{user}}.".into(),
            narrator_omniscient: "Tell the story as an all-knowing narrator. You know every event, message, secret, and thought, including what people keep from each other, and may look into any mind when it serves the story. Nobody in the story learns something just because you know it. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_limited: "Tell the story in the third person, staying close to {{focus}}. Tell only what {{focus}} sees, hears, remembers, thinks, and feels. Everyone else is seen from the outside: never state their thoughts, or anything {{focus}} has no way to know. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_observer: "Tell the story in the third person like a camera beside {{focus}}. Report only what could be seen and heard there. Never state a thought or feeling, not even of {{focus}}: let faces, actions, and words show them. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_first_person: "Tell the story in the first person, in the voice of {{focus}}. Tell only what {{focus}} sees, hears, remembers, thinks, and feels, and let that voice misjudge people when {{focus}} would. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            translate: "Translate the message into {{language}}. Keep names, tone, line breaks, and markup such as *asterisks* and HTML tags. Output only the translation.".into(),
            chapter_summary: "Summarize this chapter of a story in {{language}}, in at most eight sentences, in the past tense. Keep who did and said what, what changed between people, promises, places, and anything a later chapter may need. Only what happened: no judgement, no guesses, no heading. Output only the summary.".into(),
            aside: "You help with a story. Do what the message asks, using the story so far when it is given. Output only what was asked for, in the language of the request.".into(),
            routine: "Write the ordinary week of this person as a JSON array of 3 to 8 objects: {\"days\":[1,2,3,4,5],\"from\":\"09:00\",\"to\":\"18:00\",\"status\":\"busy\",\"place\":\"\",\"label\":\"\"}. days: 1 is Monday, 7 is Sunday. status: busy (cannot answer the phone), sleep, or free. Include sleep. Times do not overlap on one day; a night may end after midnight. label and place are a few words in {{language}}. Follow the person's job, age, and habits; guess modestly what is not said. Output only the JSON.".into(),
            call: "This is a voice call. Write only what the speaker says aloud, one or two short spoken sentences, without narration, actions, quotation marks, tags, or pictures. Sounds heard over the phone may stand in parentheses.".into(),
            transfer: "Money can be sent in this chat by writing <transfer amount=\"10000\">memo</transfer>, with a whole amount in won. To answer money you were sent, write <transfer amount=\"10000\" status=\"accepted\"></transfer> or status=\"returned\". Send money only when it truly fits the moment, never as a habit.".into(),
            image_prompt: "Describe the last moment of this scene as one English image prompt of comma-separated phrases: who is visible, looks, clothes, pose, expression, place, light, and mood. Leave out names, dialogue, and anything unseen. Output only the prompt.".into(),
        }
    }
}

pub const FILE_NAME: &str = "app_settings.json";

/// Off by default, because turning it on is the consent to pay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaChoiceV1 {
    pub enabled: bool,
    pub profile_id: Option<String>,
    /// Empty uses the profile's default model.
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaSettingsV1 {
    pub translation: MediaChoiceV1,
    pub translation_language: String,
    /// What the person's own words are turned into before they are sent.
    pub input_language: String,
    pub speech: MediaChoiceV1,
    /// Used for people without a voice of their own.
    pub voice: String,
    pub image: MediaChoiceV1,
    /// Added after every image prompt.
    pub image_style: String,
    pub image_negative: String,
    pub image_width: u32,
    pub image_height: u32,
}
impl Default for MediaSettingsV1 {
    fn default() -> Self {
        Self {
            translation: Default::default(),
            translation_language: "Korean".into(),
            input_language: "English".into(),
            speech: Default::default(),
            voice: "Kore".into(),
            image: Default::default(),
            image_style: String::new(),
            image_negative: String::new(),
            image_width: 832,
            image_height: 1216,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ColorModeV1 {
    /// Follows the device.
    #[default]
    System,
    Light,
    Dark,
}

/// How story text looks unless a story says otherwise. None is the look of the app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TextLookV1 {
    /// Percent.
    pub size: Option<u32>,
    /// Rem.
    pub width: Option<u32>,
    /// Hundredths.
    pub line: Option<u32>,
    pub serif: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MessageStyleV1 {
    /// Bubbles when the theme has them, plain text otherwise.
    #[default]
    Theme,
    Plain,
    /// Every message in a card as wide as the page.
    Card,
    Bubble,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FaceShapeV1 {
    #[default]
    Circle,
    Rounded,
    Portrait,
    None,
}

/// How messages stand in a story.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageLookV1 {
    pub style: MessageStyleV1,
    pub character_face: FaceShapeV1,
    pub persona_face: FaceShapeV1,
    pub show_time: bool,
    pub show_number: bool,
    pub show_tokens: bool,
}
impl Default for MessageLookV1 {
    fn default() -> Self {
        Self {
            style: Default::default(),
            character_face: Default::default(),
            persona_face: Default::default(),
            show_time: true,
            show_number: true,
            show_tokens: false,
        }
    }
}

// `default` keeps the saved file readable when a setting is added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettingsV1 {
    pub language: String,
    /// A theme name from the interface.
    pub theme: String,
    /// Worn in place of `theme` in disguise mode.
    pub disguise_theme: String,
    pub color_mode: ColorModeV1,
    pub text_look: TextLookV1,
    pub message_look: MessageLookV1,
    pub default_profile_id: Option<String>,
    pub default_model: Option<String>,
    /// Who the person is in a new story.
    pub default_persona_id: Option<String>,
    pub proactive_poll_interval_secs: u32,
    /// Deleting skips the trash and cannot be undone.
    pub delete_permanently: bool,
    /// Lets the model write story cards. Existing ones are always drawn.
    pub story_cards: bool,
    /// Gathers and joins memories, and tells the model what they and the chapter summaries say.
    pub memory_summaries: bool,
    /// How many of the latest entries of a summarized chapter are still sent whole.
    pub chapter_recent: u32,
    /// Font item ids for the interface, the story text, and code.
    pub app_font_id: Option<String>,
    pub text_font_id: Option<String>,
    pub mono_font_id: Option<String>,
    pub media: MediaSettingsV1,
    pub utility_prompts: UtilityPromptsV1,
}

impl Default for AppSettingsV1 {
    fn default() -> Self {
        Self {
            language: "ko".into(),
            theme: "sketchbook".into(),
            disguise_theme: "kakao".into(),
            text_look: Default::default(),
            message_look: Default::default(),
            color_mode: Default::default(),
            default_profile_id: None,
            default_model: None,
            default_persona_id: None,
            proactive_poll_interval_secs: 30,
            delete_permanently: false,
            story_cards: false,
            memory_summaries: true,
            chapter_recent: 8,
            app_font_id: None,
            text_font_id: None,
            mono_font_id: None,
            media: Default::default(),
            utility_prompts: UtilityPromptsV1::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UtilityPromptsPatchV1 {
    pub memory_extract: Option<String>,
    pub memory_compress: Option<String>,
    pub proactive_dm: Option<String>,
    pub handoff_recap: Option<String>,
    pub ghostwrite: Option<String>,
    pub continue_reply: Option<String>,
    pub regenerate_reply: Option<String>,
    pub stickers: Option<String>,
    pub variables: Option<String>,
    pub cards: Option<String>,
    pub author: Option<String>,
    pub speakers: Option<String>,
    pub narrator_omniscient: Option<String>,
    pub narrator_limited: Option<String>,
    pub narrator_observer: Option<String>,
    pub narrator_first_person: Option<String>,
    pub translate: Option<String>,
    pub image_prompt: Option<String>,
    pub chapter_summary: Option<String>,
    pub aside: Option<String>,
    pub routine: Option<String>,
    pub call: Option<String>,
    pub transfer: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatchV1 {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub disguise_theme: Option<String>,
    pub text_look: Option<TextLookV1>,
    pub message_look: Option<MessageLookV1>,
    pub color_mode: Option<ColorModeV1>,
    pub default_profile_id: Option<String>,
    pub clear_default_profile: Option<bool>,
    pub default_model: Option<String>,
    pub clear_default_model: Option<bool>,
    /// An empty id clears it.
    pub default_persona_id: Option<String>,
    pub proactive_poll_interval_secs: Option<u32>,
    pub delete_permanently: Option<bool>,
    pub story_cards: Option<bool>,
    pub memory_summaries: Option<bool>,
    /// From 5 to 10.
    pub chapter_recent: Option<u32>,
    /// An empty id goes back to the built-in font.
    pub app_font_id: Option<String>,
    pub text_font_id: Option<String>,
    pub mono_font_id: Option<String>,
    pub media: Option<MediaSettingsV1>,
    pub utility_prompts: Option<UtilityPromptsPatchV1>,
}

pub struct AppSettingsService {
    path: PathBuf,
    state: Mutex<AppSettingsV1>,
}

impl AppSettingsService {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppSettingsV1>(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            state: Mutex::new(loaded),
        }
    }

    pub fn get(&self) -> AppSettingsV1 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update(&self, patch: AppSettingsPatchV1) -> Result<AppSettingsV1, String> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        if let Some(lang) = patch.language {
            let trimmed = lang.trim().to_ascii_lowercase();
            if trimmed == "ko" || trimmed == "en" {
                next.language = trimmed;
            }
        }
        if let Some(theme) = patch.theme {
            next.theme = Some(theme.trim().to_owned())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| AppSettingsV1::default().theme);
        }
        if let Some(theme) = patch.disguise_theme {
            next.disguise_theme = Some(theme.trim().to_owned())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| AppSettingsV1::default().disguise_theme);
        }
        if let Some(look) = patch.text_look {
            next.text_look = TextLookV1 {
                size: look.size.map(|n| n.clamp(80, 150)),
                width: look.width.map(|n| n.clamp(28, 64)),
                line: look.line.map(|n| n.clamp(130, 230)),
                serif: look.serif,
            };
        }
        if let Some(look) = patch.message_look {
            next.message_look = look;
        }
        if let Some(mode) = patch.color_mode {
            next.color_mode = mode;
        }
        if patch.clear_default_profile == Some(true) {
            next.default_profile_id = None;
        } else if let Some(pid) = patch.default_profile_id {
            let trimmed = pid.trim();
            next.default_profile_id = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        if patch.clear_default_model == Some(true) {
            next.default_model = None;
        } else if let Some(model) = patch.default_model {
            let trimmed = model.trim();
            next.default_model = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        if let Some(id) = patch.default_persona_id {
            next.default_persona_id = Some(id.trim().to_owned()).filter(|id| !id.is_empty());
        }
        if let Some(interval) = patch.proactive_poll_interval_secs {
            next.proactive_poll_interval_secs = interval.min(3600);
        }
        if let Some(permanently) = patch.delete_permanently {
            next.delete_permanently = permanently;
        }
        if let Some(on) = patch.story_cards {
            next.story_cards = on;
        }
        if let Some(on) = patch.memory_summaries {
            next.memory_summaries = on;
        }
        if let Some(n) = patch.chapter_recent {
            next.chapter_recent = n.clamp(5, 10);
        }
        for (slot, id) in [
            (&mut next.app_font_id, patch.app_font_id),
            (&mut next.text_font_id, patch.text_font_id),
            (&mut next.mono_font_id, patch.mono_font_id),
        ] {
            if let Some(id) = id {
                *slot = Some(id.trim().to_owned()).filter(|id| !id.is_empty());
            }
        }
        if let Some(media) = patch.media {
            next.media = media;
        }
        if let Some(p) = patch.utility_prompts {
            let defs = UtilityPromptsV1::default();
            if let Some(v) = p.memory_extract {
                next.utility_prompts.memory_extract = if v.trim().is_empty() { defs.memory_extract } else { v };
            }
            if let Some(v) = p.memory_compress {
                next.utility_prompts.memory_compress = if v.trim().is_empty() { defs.memory_compress } else { v };
            }
            if let Some(v) = p.proactive_dm {
                next.utility_prompts.proactive_dm = if v.trim().is_empty() { defs.proactive_dm } else { v };
            }
            if let Some(v) = p.speakers {
                next.utility_prompts.speakers = if v.trim().is_empty() { defs.speakers } else { v };
            }
            if let Some(v) = p.author {
                next.utility_prompts.author = if v.trim().is_empty() { defs.author } else { v };
            }
            if let Some(v) = p.narrator_omniscient {
                next.utility_prompts.narrator_omniscient = if v.trim().is_empty() { defs.narrator_omniscient } else { v };
            }
            if let Some(v) = p.narrator_limited {
                next.utility_prompts.narrator_limited = if v.trim().is_empty() { defs.narrator_limited } else { v };
            }
            if let Some(v) = p.narrator_observer {
                next.utility_prompts.narrator_observer = if v.trim().is_empty() { defs.narrator_observer } else { v };
            }
            if let Some(v) = p.narrator_first_person {
                next.utility_prompts.narrator_first_person = if v.trim().is_empty() { defs.narrator_first_person } else { v };
            }
            if let Some(v) = p.handoff_recap {
                next.utility_prompts.handoff_recap = if v.trim().is_empty() { defs.handoff_recap } else { v };
            }
            if let Some(v) = p.ghostwrite {
                next.utility_prompts.ghostwrite = if v.trim().is_empty() { defs.ghostwrite } else { v };
            }
            if let Some(v) = p.continue_reply {
                next.utility_prompts.continue_reply = if v.trim().is_empty() { defs.continue_reply } else { v };
            }
            if let Some(v) = p.regenerate_reply {
                next.utility_prompts.regenerate_reply = if v.trim().is_empty() { defs.regenerate_reply } else { v };
            }
            if let Some(v) = p.stickers {
                next.utility_prompts.stickers = if v.trim().is_empty() { defs.stickers } else { v };
            }
            if let Some(v) = p.cards {
                next.utility_prompts.cards = if v.trim().is_empty() { defs.cards } else { v };
            }
            if let Some(v) = p.variables {
                next.utility_prompts.variables = if v.trim().is_empty() { defs.variables } else { v };
            }
            if let Some(v) = p.translate {
                next.utility_prompts.translate = if v.trim().is_empty() { defs.translate } else { v };
            }
            if let Some(v) = p.aside {
                next.utility_prompts.aside = if v.trim().is_empty() { defs.aside } else { v };
            }
            if let Some(v) = p.routine {
                next.utility_prompts.routine = if v.trim().is_empty() { defs.routine } else { v };
            }
            if let Some(v) = p.call {
                next.utility_prompts.call = if v.trim().is_empty() { defs.call } else { v };
            }
            if let Some(v) = p.transfer {
                next.utility_prompts.transfer = if v.trim().is_empty() { defs.transfer } else { v };
            }
            if let Some(v) = p.chapter_summary {
                next.utility_prompts.chapter_summary = if v.trim().is_empty() { defs.chapter_summary } else { v };
            }
            if let Some(v) = p.image_prompt {
                next.utility_prompts.image_prompt = if v.trim().is_empty() { defs.image_prompt } else { v };
            }
        }
        self.persist(&next)?;
        *guard = next.clone();
        Ok(next)
    }

    pub fn reset_utility_prompts(&self) -> Result<AppSettingsV1, String> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        next.utility_prompts = UtilityPromptsV1::default();
        self.persist(&next)?;
        *guard = next.clone();
        Ok(next)
    }

    fn persist(&self, settings: &AppSettingsV1) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_saved_before_an_option_existed_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE_NAME),
            r#"{"language":"en","proactivePollIntervalSecs":90,"utilityPrompts":{"ghostwrite":"mine"}}"#,
        )
        .unwrap();
        let settings = AppSettingsService::open(dir.path()).get();
        assert_eq!(settings.utility_prompts.ghostwrite, "mine");
        assert!(settings.utility_prompts.stickers.contains("{{stickers}}"));
        assert_eq!((settings.language.as_str(), settings.proactive_poll_interval_secs), ("en", 90));
        assert!(!settings.delete_permanently);
        assert_eq!((settings.theme.as_str(), settings.color_mode), ("sketchbook", ColorModeV1::System));
        assert_eq!((settings.disguise_theme.as_str(), settings.text_look), ("kakao", TextLookV1::default()));
        assert_eq!(settings.message_look, MessageLookV1::default());
    }
}
