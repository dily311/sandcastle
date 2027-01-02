//! Persistent global application settings and customizable utility prompt overrides.
//!
//! Stored atomically in `<app_data_dir>/app_settings.json` (zero SQLite schema changes).

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct UtilityPromptsV1 {
    pub memory_extract: String,
    pub memory_compress: String,
    /// Asks for words that find memories. The latest entries follow.
    pub memory_query: String,
    /// Lets the reply hesitate and ask for a lookup in the next turn via `<recall>...</recall>`.
    pub recall: String,
    /// Lets the reply record or close short-term notes via `<note ...>...</note>`.
    pub notes: String,
    /// `{{bgm}}` becomes the scenes with music of the story, one `label: mood` per line. Used in scenes while auto switching is on.
    pub bgm: String,
    pub proactive_dm: String,
    pub handoff_recap: String,
    pub ghostwrite: String,
    pub continue_reply: String,
    pub regenerate_reply: String,
    /// `{{stickers}}` becomes the list. Used in phone chats that have stickers.
    pub stickers: String,
    /// `{{variables}}` becomes the readable variables with their rules and values.
    pub variables: String,
    /// `{{cards}}` becomes the tags the person made, and `{{images}}` the pictures of the characters. Used while story cards are on.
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
    /// Answers questions about a story, apart from it.
    pub agent: String,
    /// Asks for a week as JSON. The card of the person follows.
    pub routine: String,
    /// Asks for words as JSON. The card of the person and what they lived through follow.
    pub phone_profile: String,
    /// Asks for new feed posts, comments, and likes as JSON. The contacts and current feed follow.
    pub phone_feed: String,
    /// Told in a game while one of its scenes is on. `{{title}}` and `{{brief}}` are that scene.
    pub game_scene: String,
    /// Asks for the staging of some entries as JSON. `{{people}}` and `{{backgrounds}}` are what there is.
    pub stage_direction: String,
    /// Used on the phone while people talk by voice.
    pub call: String,
    /// Used in phone chats.
    pub transfer: String,
}

impl Default for UtilityPromptsV1 {
    fn default() -> Self {
        Self {
            memory_extract: "Extract memories from the supplied events: only durable facts, promises, and what each person believes or remembers, grounded strictly in the events. Name the place, the objects, and the weather when they would help to recall it later.".into(),
            memory_compress: "Compress the supplied summaries into one, in order of time. Keep who knows what, open promises, and key plot details, and use only what is supplied.".into(),
            memory_query: "You help find old memories, which are written in English. Read the latest entries and list up to 20 English search words for the past events, places, objects, and people that the last one may be about. Use the earlier entries only to understand what it refers to. Include synonyms and other forms of a word (lend, lent, borrow), and spell names and place names exactly as they are written. Answer only with the words, separated by commas.".into(),
            recall: "When asked about something from the past that is not in the conversation or Memory above, never invent an answer. Hesitate naturally in character and end the reply with one block: <recall>search words in English and in the story's language</recall> (at most 200 characters; English words search memories and story-language words search earlier dialogue). Leave <recall> out when the answer is already above or no lookup is needed.".into(),
            notes: "When this reply introduces, updates, or finishes an important short-term fact, goal, unspoken intent, or rule that must not be forgotten once it scrolls away, you may end the reply with at most 2 tags (up to 200 characters each): <note kind=\"turn\" key=\"short_key\">concise English note keeping proper nouns in their original script</note> (kind: turn, goal, intent, or rule), or <note key=\"short_key\" done /> when an existing note under Notes above is finished. Ground notes strictly in the conversation and Memory, never repeat unchanged notes already listed under Notes, and trust the raw dialogue over older notes whenever they conflict. Leave <note> out when nothing new needs to be noted.".into(),
            bgm: "Background music follows the mood of this story. These scenes have music, one per line as label: mood.\n{{bgm}}\nWhen the mood of the scene clearly turns into one of them, end the reply with one tag: <bgm>label</bgm>, using an exact label from the list. Write <bgm>off</bgm> only when the music should stop. Leave the tag out while the mood stays the same, never invent labels, and never mention the music in the story.".into(),
            proactive_dm: "Send a natural, in-character proactive check-in message consistent with the character's current routine and recent shared memories.".into(),
            handoff_recap: "Summarize the recent phone conversation concisely so the scene transition feels seamless.".into(),
            ghostwrite: "Write the next reply strictly from the user persona's point of view, matching the user's established voice and current scene context. Output only the reply text.".into(),
            continue_reply: "Continue seamlessly from the exact end of the previous assistant message without repeating already written sentences. Output only the continuation text.".into(),
            regenerate_reply: "Write an alternative in-character response to the preceding conversation, offering a fresh phrasing or beat while respecting all established facts.".into(),
            stickers: "In this phone chat a sticker is a line of its own: <sticker>Pack/name</sticker>. When one fits the mood, the character may send one, using an exact name from this list without its meaning. Never invent names. Available stickers: {{stickers}}".into(),
            variables: "Current story state:\n{{variables}}\nWhen this reply changes a writable value, end it with one block: <updateVar>{\"set\":{\"name\":value},\"add\":{\"name\":amount}}</updateVar>. Use the exact names, stay inside the limits, and leave the block out when nothing changed. Never mention these values as a list in the story.".into(),
            cards: "A reply can hold a small screen, built from these parts. Choose and arrange them yourself to fit the moment:\n<Box title=\"\" tone=\"\">…</Box> — a card that holds other parts\n<Stack direction=\"row\" align=\"center\" gap=\"small\">…</Stack> — parts below one another, or beside one another with direction=\"row\"\n<Grid columns=\"2\">…</Grid> — parts in one to four columns\n<Text bold size=\"large\" align=\"center\">words</Text> — also italic, muted, size=\"small\", align=\"end\"\n<Table title=\"\">rows like | bread | 3 |, one per line; a line |---|---| after the first row makes it the head</Table>\n<Gauge label=\"\" value=\"30\" max=\"100\" tone=\"\" /> — how full something is\n<Stat label=\"\" value=\"\" note=\"\" /> — one value and its name\n<Badge tone=\"\">word</Badge> and <Divider />\n<Fold title=\"\">…</Fold> — opens when pressed, for what is turned over or read on\n<Image person=\"\" label=\"\" caption=\"\" /> — a picture of a character. Only these exist, as person (labels): {{images}}\n<Button value=\"what the user does\">short label</Button> — something the user can do with what is shown\n<Choice>what the user could say or do</Choice>\ntone: gray, green, blue, purple, yellow, red, or paper for letters and handwriting.\nTags made for this story, used the same way: {{cards}}\nBuild a screen only when the scene itself puts such a thing before someone's eyes in this reply: a menu, receipt, letter, ticket, notice, status window, score, phone screen, or an object examined closely. Small talk, quiet moments, and passing props such as a cup of tea stay in prose, so most replies have none. Never bring in an object just to show it, keep to one <Box> in a reply, and show only values the story has given. Only at a real turning point, end the reply with two or three <Choice> lines. Quote every attribute, close every tag, and keep long text between tags. Keep telling the story around the screen, and do not repeat its content in prose. Never write HTML, styles, or other tags.".into(),
            author: "You are the author of this story and know everything in it: every scene, message, and memory. The characters do not. Let each one act and speak only from what they could have seen, heard, or been told, and keep secrets kept until the story reveals them.".into(),
            speakers: "This story has several people of its own: {{names}}. You play all of them, and tell what happens around them. Write each spoken line as a line of its own in the form [Name|mood]: what they say, using the exact name and one or two words for the mood. Everything that is not speech stays plain prose without this form. Not everyone has to speak in every reply. Never speak for {{user}}.".into(),
            narrator_omniscient: "Tell the story as an all-knowing narrator. You know every event, message, secret, and thought, including what people keep from each other, and may look into any mind when it serves the story. Nobody in the story learns something just because you know it. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_limited: "Tell the story in the third person, staying close to {{focus}}. Tell only what {{focus}} sees, hears, remembers, thinks, and feels. Everyone else is seen from the outside: never state their thoughts, or anything {{focus}} has no way to know. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_observer: "Tell the story in the third person like a camera beside {{focus}}. Report only what could be seen and heard there. Never state a thought or feeling, not even of {{focus}}: let faces, actions, and words show them. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            narrator_first_person: "Tell the story in the first person, in the voice of {{focus}}. Tell only what {{focus}} sees, hears, remembers, thinks, and feels, and let that voice misjudge people when {{focus}} would. Never decide what {{user}} says or does, and leave room for {{user}} to act.".into(),
            translate: "Translate the message into {{language}}. Keep names, tone, line breaks, and markup such as *asterisks* and HTML tags. Output only the translation.".into(),
            chapter_summary: "Summarize this chapter of a story in {{language}}, in at most eight sentences, in the past tense. Keep who did and said what, what changed between people, promises, places, and anything a later chapter may need. Only what happened: no judgement, no guesses, no heading. Output only the summary.".into(),
            aside: "You help with a story. Do what the message asks, using the story so far when it is given. Output only what was asked for, in the language of the request.".into(),
            agent: "You talk with the person who is writing this story, about the story. Answer from the story so far, the memories, and the talk before this question, and say so when they do not tell. You are not a character and nothing you say becomes part of the story. Answer briefly, in the language of the question.".into(),
            routine: "Write the ordinary week of this person as a JSON array of 3 to 8 objects: {\"days\":[1,2,3,4,5],\"from\":\"09:00\",\"to\":\"18:00\",\"status\":\"busy\",\"place\":\"\",\"label\":\"\"}. days: 1 is Monday, 7 is Sunday. status: busy (cannot answer the phone), sleep, or free. Include sleep. Times do not overlap on one day; a night may end after midnight. label and place are a few words in {{language}}. Follow the person's job, age, and habits; guess modestly what is not said. Output only the JSON.".into(),
            phone_profile: "Write the messenger profile this person would set for themselves right now, as one JSON object: {\"status\":\"\",\"note\":\"\",\"songTitle\":\"\",\"songArtist\":\"\"}. status: the line under their name, at most 20 characters. note: a small note on the wall of the profile, one or two short lines. songTitle and songArtist: a song they would show there. Write in {{language}} and in their own voice. Let their mood after what happened lately show, but tell nothing they would keep from the people who can see it. Output only the JSON.".into(),
            phone_feed: "Update the phone's social feed in {{language}}. Each contact knows only the public feed and what is listed under their own name—never leak secrets from another contact's section, and never write for the user. Return one JSON object: {\"posts\":[{\"author\":\"\",\"body\":\"\"}],\"comments\":[{\"postSeq\":\"12\",\"author\":\"\",\"body\":\"\"}],\"likes\":[{\"postSeq\":\"12\",\"author\":\"\"}]}. Write 1 to 2 short in-character posts from the contacts, plus up to 3 natural comments and up to 4 likes on existing posts when they fit. Use exact contact names and exact postSeq values from Current Feed. Output only the JSON.".into(),
            game_scene: "The story is at this scene now: {{title}}. {{brief}} Let it play out at its own pace. Do not name the scene, and do not run ahead of it.".into(),
            stage_direction: "You stage a story as a visual novel. Each entry begins with #id, and its lines are numbered. Say where the background or the people on stage change, using only these pictures.\nPeople and their expressions:\n{{people}}\nBackgrounds:\n{{backgrounds}}\nAnswer with one JSON object: {\"entries\":[{\"id\":\"12\",\"cues\":[{\"line\":0,\"background\":\"\",\"people\":[{\"name\":\"\",\"expression\":\"\",\"position\":\"left\"}],\"transition\":\"fade\"}]}],\"missing\":[]}. A cue holds until the next one, so write one only where something changes, and leave out what stays the same. people is everyone on stage from then on, at most three. position: left, center, or right. transition: fade or cut. Copy names exactly. missing: pictures the story needed and did not have, a few words each. Output only the JSON.".into(),
            call: "This is a voice call. Write only what the speaker says aloud, one or two short spoken sentences, without narration, actions, quotation marks, tags, or pictures. Sounds heard over the phone may stand in parentheses.".into(),
            transfer: "Money can be sent in this chat by writing <transfer amount=\"10000\">memo</transfer>, with a whole amount in won. To answer money you were sent, write <transfer amount=\"10000\" status=\"accepted\"></transfer> or status=\"returned\". Send money only when it truly fits the moment, never as a habit.".into(),
            image_prompt: "Describe the last moment of this scene as one English image prompt of comma-separated phrases: who is visible, looks, clothes, pose, expression, place, light, and mood. Leave out names, dialogue, and anything unseen. Output only the prompt.".into(),
        }
    }
}

/// Instructions that go into a reply. The others are the whole request, so nothing would be left without them.
pub const SWITCHED: [&str; 19] = [
    "variables",
    "cards",
    "stickers",
    "call",
    "transfer",
    "proactiveDm",
    "handoffRecap",
    "author",
    "speakers",
    "narratorOmniscient",
    "narratorLimited",
    "narratorObserver",
    "narratorFirstPerson",
    "continueReply",
    "regenerateReply",
    "recall",
    "notes",
    "bgm",
    "gameScene",
];
impl UtilityPromptsV1 {
    fn map(&self, change: impl Fn(&str, &mut Value)) -> serde_json::Result<Self> {
        let mut all = serde_json::to_value(self)?;
        for (name, text) in all.as_object_mut().into_iter().flatten() {
            change(name, text);
        }
        serde_json::from_value(all)
    }
    /// An empty text goes back to the one the app came with.
    fn changed(&self, patch: UtilityPromptsPatchV1) -> Result<Self, String> {
        let asked = serde_json::to_value(patch).map_err(|e| e.to_string())?;
        let first = serde_json::to_value(Self::default()).map_err(|e| e.to_string())?;
        self.map(|name, text| {
            if let Some(new) = asked[name].as_str() {
                *text = if new.trim().is_empty() { first[name].clone() } else { new.into() };
            }
        })
        .map_err(|e| e.to_string())
    }
    /// What is told while this preset is in use. An instruction it turns off is empty, and nothing is sent for it.
    pub fn under(self, preset: &BTreeMap<String, tavern::UtilityPrompt>) -> Self {
        let told = self.map(|name, text| {
            let Some(own) = preset.get(name) else { return };
            if own.on == Some(false) && SWITCHED.contains(&name) {
                *text = "".into();
            } else if let Some(own) = own.text.as_deref().filter(|t| !t.trim().is_empty()) {
                *text = own.into();
            }
        });
        told.unwrap_or(self)
    }
}

/// Sent after the prompt of the same name, because the app reads the answer by it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptFormatsV1 {
    pub memory_extract: String,
    pub memory_compress: String,
}
impl Default for PromptFormatsV1 {
    fn default() -> Self {
        Self {
            memory_extract: memory_core::extract::FORMAT.into(),
            memory_compress: memory_core::compress::FORMAT.into(),
        }
    }
}

/// What a model writes around its reasoning, when it is none of the tags the app knows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ReasoningFormatV1 {
    pub open: String,
    pub close: String,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ReasoningSettingsV1 {
    /// By the name of the model. Others are recognized by themselves.
    pub formats: BTreeMap<String, ReasoningFormatV1>,
}
const MOST_FORMAT_CHARS: usize = 100;
impl ReasoningSettingsV1 {
    pub(crate) fn digest(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for (model, fmt) in &self.formats {
            h.update((model.len() as u64).to_le_bytes());
            h.update(model.as_bytes());
            h.update((fmt.open.len() as u64).to_le_bytes());
            h.update(fmt.open.as_bytes());
            h.update((fmt.close.len() as u64).to_le_bytes());
            h.update(fmt.close.as_bytes());
        }
        format!("{:x}", h.finalize())
    }
    fn cleaned(mut self) -> Self {
        for format in self.formats.values_mut() {
            for mark in [&mut format.open, &mut format.close] {
                *mark = mark.trim().chars().take(MOST_FORMAT_CHARS).collect();
            }
        }
        self.formats.retain(|_, format| !format.open.is_empty() && !format.close.is_empty());
        self
    }
    /// Tells the reasoning of this model from its answers.
    pub fn reader(&self, model: &str) -> tavern::StreamingThinkFilter {
        let own = self.formats.get(model).map(|f| (f.open.clone(), f.close.clone()));
        tavern::StreamingThinkFilter::with(own)
    }
}

pub const FILE_NAME: &str = "app_settings.json";
pub const MIN_MEMORY_EXTRACT_EVERY: u32 = 5;
pub const MAX_MEMORY_EXTRACT_EVERY: u32 = 200;
pub const DEFAULT_MEMORY_EXTRACT_EVERY: u32 = 30;

/// Off by default, because turning it on is the consent to pay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaChoiceV1 {
    pub enabled: bool,
    pub profile_id: Option<String>,
    /// Empty uses the profile's default model.
    pub model: String,
}

/// The small model that helps with memories. Choosing one is the consent to pay for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MemoryModelV1 {
    pub profile_id: String,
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

/// Where the status panels of a story are opened from while it is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StatusPlaceV1 {
    /// A button in the first line.
    #[default]
    Top,
    /// Floats over the story and can be dragged.
    Sticker,
    /// Open below the last message.
    Inline,
    None,
}

/// Where the app's own messages appear.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NoticePlaceV1 {
    TopLeft,
    Top,
    TopRight,
    BottomLeft,
    #[default]
    Bottom,
    BottomRight,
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
    /// The picture of the story behind a sheet of text.
    Stage,
    /// Names in a column of their own.
    Script,
}

/// How spoken words stand out from the rest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SpeechMarkV1 {
    #[default]
    Plain,
    Bar,
    Underline,
    Bold,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NameMarkV1 {
    #[default]
    Plain,
    Line,
    Marker,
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
    pub speech: SpeechMarkV1,
    pub names: NameMarkV1,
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
            speech: Default::default(),
            names: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicLeaveStoryV1 {
    #[default]
    Pause,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicSettingsV1 {
    pub autoplay_in_story: bool,
    pub allow_youtube_embed: bool,
    pub volume: u8,
    pub muted: bool,
    pub fade_ms: u16,
    pub duck_percent: u8,
    pub on_leave_story: MusicLeaveStoryV1,
    /// The name of the song keeps its place on a desktop while nothing plays.
    pub always_shown: bool,
}
impl Default for MusicSettingsV1 {
    fn default() -> Self {
        Self {
            autoplay_in_story: true,
            allow_youtube_embed: false,
            volume: 60,
            muted: false,
            fade_ms: 800,
            duck_percent: 20,
            on_leave_story: MusicLeaveStoryV1::Pause,
            always_shown: false,
        }
    }
}
impl MusicSettingsV1 {
    pub fn normalize(&mut self) {
        self.volume = self.volume.min(100);
        self.fade_ms = self.fade_ms.min(3000);
        self.duck_percent = self.duck_percent.min(100);
    }
}

// `default` keeps the saved file readable when a setting is added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettingsV1 {
    #[serde(default)]
    pub music: MusicSettingsV1,
    pub language: String,
    /// Empty uses the locale-specific default presentation.
    pub date_format: String,
    /// A theme name from the interface.
    pub theme: String,
    /// Off leaves out the large picture of a theme that has one.
    pub theme_picture: bool,
    /// Worn in place of `theme` in disguise mode.
    pub disguise_theme: String,
    pub color_mode: ColorModeV1,
    pub text_look: TextLookV1,
    pub message_look: MessageLookV1,
    pub reasoning: ReasoningSettingsV1,
    pub default_profile_id: Option<String>,
    pub default_model: Option<String>,
    /// Who the person is in a new story.
    pub default_persona_id: Option<String>,
    pub proactive_poll_interval_secs: u32,
    /// Deleting skips the trash and cannot be undone.
    pub delete_permanently: bool,
    /// Lets the model write story cards. Existing ones are always drawn.
    pub story_cards: bool,
    /// Stories may be played as games. Off hides it all and leaves the values of games as they are.
    pub game_enabled: bool,
    /// Pictures, sound, and video of other sites load by themselves.
    pub external_media: bool,
    pub status_place: StatusPlaceV1,
    pub notice_place: NoticePlaceV1,
    /// The title bar of the system around the window, instead of buttons drawn by the page.
    pub window_frame: bool,
    /// Automatically runs `memory_extract` in the background once enough unextracted messages accumulate.
    pub memory_auto_extract: bool,
    /// Unextracted message count in a channel before automatic extraction triggers after a reply.
    pub memory_extract_every: u32,
    /// Gathers, joins, and looks for memories. Without one there are no memories and no chapter summaries in a prompt.
    pub memory_model: Option<MemoryModelV1>,
    /// How many of the latest entries of a summarized chapter are still sent whole.
    pub chapter_recent: u32,
    /// Font item ids for the interface, the story text, and code.
    pub app_font_id: Option<String>,
    pub text_font_id: Option<String>,
    pub mono_font_id: Option<String>,
    pub media: MediaSettingsV1,
    pub utility_prompts: UtilityPromptsV1,
}

impl AppSettingsV1 {
    pub fn remembers(&self) -> bool {
        self.memory_model.is_some()
    }
}

impl Default for AppSettingsV1 {
    fn default() -> Self {
        Self {
            music: Default::default(),
            language: "ko".into(),
            date_format: String::new(),
            theme: "butter".into(),
            theme_picture: true,
            disguise_theme: "kakao".into(),
            text_look: Default::default(),
            message_look: Default::default(),
            reasoning: Default::default(),
            color_mode: Default::default(),
            default_profile_id: None,
            default_model: None,
            default_persona_id: None,
            proactive_poll_interval_secs: 30,
            delete_permanently: false,
            story_cards: false,
            game_enabled: false,
            external_media: false,
            status_place: Default::default(),
            notice_place: Default::default(),
            window_frame: false,
            memory_auto_extract: false,
            memory_extract_every: DEFAULT_MEMORY_EXTRACT_EVERY,
            memory_model: None,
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
    pub memory_query: Option<String>,
    pub recall: Option<String>,
    pub notes: Option<String>,
    pub bgm: Option<String>,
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
    pub agent: Option<String>,
    pub routine: Option<String>,
    pub phone_profile: Option<String>,
    pub phone_feed: Option<String>,
    pub game_scene: Option<String>,
    pub stage_direction: Option<String>,
    pub call: Option<String>,
    pub transfer: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatchV1 {
    pub music: Option<MusicSettingsV1>,
    pub language: Option<String>,
    pub date_format: Option<String>,
    pub theme: Option<String>,
    pub theme_picture: Option<bool>,
    pub disguise_theme: Option<String>,
    pub text_look: Option<TextLookV1>,
    pub message_look: Option<MessageLookV1>,
    pub reasoning: Option<ReasoningSettingsV1>,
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
    pub game_enabled: Option<bool>,
    pub external_media: Option<bool>,
    pub status_place: Option<StatusPlaceV1>,
    pub notice_place: Option<NoticePlaceV1>,
    pub window_frame: Option<bool>,
    pub memory_auto_extract: Option<bool>,
    /// From 5 to 200.
    pub memory_extract_every: Option<u32>,
    /// An empty profile id clears it.
    pub memory_model: Option<MemoryModelV1>,
    /// From 5 to 10.
    pub chapter_recent: Option<u32>,
    /// An empty id goes back to the built-in font.
    pub app_font_id: Option<String>,
    pub text_font_id: Option<String>,
    pub mono_font_id: Option<String>,
    pub media: Option<MediaSettingsV1>,
    pub utility_prompts: Option<UtilityPromptsPatchV1>,
}

use crate::story_store::AndroidWriteGate;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Debug, thiserror::Error)]
pub enum AppSettingsError {
    #[error("EPUB_WRITE_IN_PROGRESS")]
    EpubWriteInProgress,
    #[error("{0}")]
    Io(String),
}
impl From<String> for AppSettingsError {
    fn from(error: String) -> Self {
        Self::Io(error)
    }
}

const LUXON_TOKENS: &[&str] = &[
    "MMMMM", "MMMM", "MMM", "MM", "M", "yyyy", "yy", "dd", "d", "ccccc", "cccc", "ccc", "c", "EEEEE", "EEEE", "EEE", "DDDD", "DDD", "DD", "D", "HH", "H", "hh",
    "h", "mm", "m", "ss", "s", "a", "tt", "t",
];

/// Valid Luxon date format: empty (locale default), or valid Luxon tokens containing either a
/// localized date macro (D-DDDD) or both month (M-MMMMM) and day (d/dd). Must match dateFormat.svelte.ts.
fn valid_date_format(value: &str) -> bool {
    let mut rest = value.trim();
    if rest.is_empty() {
        return true;
    }
    if rest.chars().count() > 48 {
        return false;
    }
    let mut has_macro = false;
    let mut has_month = false;
    let mut has_day = false;
    while !rest.is_empty() {
        if let Some(after_open) = rest.strip_prefix('\'') {
            let mut r = after_open;
            let mut closed = false;
            while !r.is_empty() {
                if let Some(after_quote) = r.strip_prefix('\'') {
                    if let Some(after_escaped) = after_quote.strip_prefix('\'') {
                        r = after_escaped;
                    } else {
                        r = after_quote;
                        closed = true;
                        break;
                    }
                } else if let Some(ch) = r.chars().next() {
                    r = &r[ch.len_utf8()..];
                }
            }
            if !closed {
                return false;
            }
            rest = r;
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            if ch.is_ascii_alphabetic() {
                let Some(token) = LUXON_TOKENS.iter().copied().find(|tok| rest.starts_with(tok)) else {
                    return false;
                };
                let tail = &rest[token.len()..];
                if tail.starts_with(ch) {
                    return false;
                }
                if token.starts_with('D') {
                    has_macro = true;
                } else if token.starts_with('M') {
                    has_month = true;
                } else if token == "d" || token == "dd" {
                    has_day = true;
                }
                rest = tail;
            } else {
                if !matches!(
                    ch,
                    ' ' | '.' | '/' | ',' | '-' | ':' | '(' | ')' | '·' | '~' | '년' | '월' | '일' | '시' | '분' | '초' | '요'
                ) {
                    return false;
                }
                rest = &rest[ch.len_utf8()..];
            }
        }
    }
    has_macro || (has_month && has_day)
}

pub struct AppSettingsService {
    pub(crate) epub_settings_gate: Arc<tokio::sync::RwLock<()>>,
    pub(crate) android_write_gate: AndroidWriteGate,
    pub(crate) reasoning_settings_epoch: Arc<AtomicU64>,
    pub(crate) settings_gate: Arc<std::sync::RwLock<()>>,
    pub(crate) mutation_seq: Arc<AtomicU64>,
    path: PathBuf,
    state: Mutex<AppSettingsV1>,
}

impl AppSettingsService {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let mut loaded = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppSettingsV1>(&raw).ok())
            .unwrap_or_default();
        loaded.music.normalize();
        if !valid_date_format(&loaded.date_format) {
            loaded.date_format.clear();
        }
        loaded.memory_extract_every = loaded.memory_extract_every.clamp(MIN_MEMORY_EXTRACT_EVERY, MAX_MEMORY_EXTRACT_EVERY);
        Self {
            path,
            state: Mutex::new(loaded),
            epub_settings_gate: Default::default(),
            android_write_gate: Default::default(),
            reasoning_settings_epoch: Default::default(),
            settings_gate: Arc::new(std::sync::RwLock::new(())),
            mutation_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn mutation_seq(&self) -> u64 {
        self.mutation_seq.load(Ordering::SeqCst)
    }

    pub(crate) fn settings_gate(&self) -> &Arc<std::sync::RwLock<()>> {
        &self.settings_gate
    }

    pub fn get(&self) -> AppSettingsV1 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update(&self, patch: AppSettingsPatchV1) -> Result<AppSettingsV1, AppSettingsError> {
        let _write = self.epub_settings_gate.try_write().map_err(|_| AppSettingsError::EpubWriteInProgress)?;
        if self.android_write_gate.is_active() {
            return Err(AppSettingsError::EpubWriteInProgress);
        }
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        if let Some(music) = patch.music {
            next.music = music;
        }
        next.music.normalize();
        if let Some(lang) = patch.language {
            let trimmed = lang.trim().to_ascii_lowercase();
            if trimmed == "ko" || trimmed == "en" {
                next.language = trimmed;
            }
        }
        if let Some(format) = patch.date_format {
            if valid_date_format(&format) {
                next.date_format = format.trim().to_owned();
            }
        }
        if let Some(theme) = patch.theme {
            next.theme = Some(theme.trim().to_owned())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| AppSettingsV1::default().theme);
        }
        if let Some(on) = patch.theme_picture {
            next.theme_picture = on;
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
        if let Some(reasoning) = patch.reasoning {
            next.reasoning = reasoning.cleaned();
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
        if let Some(on) = patch.game_enabled {
            next.game_enabled = on;
        }
        if let Some(on) = patch.external_media {
            next.external_media = on;
        }
        if let Some(place) = patch.status_place {
            next.status_place = place;
        }
        if let Some(place) = patch.notice_place {
            next.notice_place = place;
        }
        if let Some(on) = patch.window_frame {
            next.window_frame = on;
        }
        if let Some(on) = patch.memory_auto_extract {
            next.memory_auto_extract = on;
        }
        if let Some(n) = patch.memory_extract_every {
            next.memory_extract_every = n.clamp(MIN_MEMORY_EXTRACT_EVERY, MAX_MEMORY_EXTRACT_EVERY);
        }
        if let Some(choice) = patch.memory_model {
            let (profile_id, model) = (choice.profile_id.trim().to_owned(), choice.model.trim().to_owned());
            next.memory_model = (!profile_id.is_empty()).then_some(MemoryModelV1 { profile_id, model });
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
            next.utility_prompts = next.utility_prompts.changed(p)?;
        }
        self.persist(&next)?;
        let _settings_write = self.settings_gate.write().unwrap_or_else(|e| e.into_inner());
        *guard = next.clone();
        self.reasoning_settings_epoch.fetch_add(1, Ordering::SeqCst);
        self.mutation_seq.fetch_add(1, Ordering::SeqCst);
        Ok(next)
    }

    /// A provider that is gone gathers no memories.
    pub fn forget_helper(&self, profile_id: &str) -> Result<(), String> {
        if self.get().memory_model.is_some_and(|m| m.profile_id == profile_id) {
            self.update(AppSettingsPatchV1 {
                memory_model: Some(MemoryModelV1 {
                    profile_id: String::new(),
                    model: String::new(),
                }),
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        }
        Ok(())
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
impl AppSettingsPatchV1 {
    /// Memory on, with a helper that cannot be called, or off.
    pub fn remembering(on: bool) -> Self {
        Self {
            memory_model: Some(MemoryModelV1 {
                profile_id: if on { "gone" } else { "" }.into(),
                model: String::new(),
            }),
            ..Default::default()
        }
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
        assert_eq!((settings.theme.as_str(), settings.color_mode), ("butter", ColorModeV1::System));
        assert_eq!((settings.disguise_theme.as_str(), settings.text_look), ("kakao", TextLookV1::default()));
        assert_eq!(settings.message_look, MessageLookV1::default());
    }

    #[test]
    fn date_format_is_persisted_and_invalid_input_keeps_the_default_or_previous_value() {
        let dir = tempfile::tempdir().unwrap();
        let service = AppSettingsService::open(dir.path());
        assert!(service.get().date_format.is_empty());
        for good in ["yyyy-MM-dd", "yyyy년 M월 d일 (ccc)", "MMM d, yyyy", "DD", "MM/dd"] {
            assert_eq!(
                service
                    .update(AppSettingsPatchV1 {
                        date_format: Some(good.into()),
                        ..Default::default()
                    })
                    .unwrap()
                    .date_format,
                good
            );
        }
        for bad in ["yyyy-MM-QQ", "YYYY-MM-DD", "yyyy", "HH:mm", "'unclosed"] {
            assert_eq!(
                service
                    .update(AppSettingsPatchV1 {
                        date_format: Some(bad.into()),
                        ..Default::default()
                    })
                    .unwrap()
                    .date_format,
                "MM/dd"
            );
        }
        assert_eq!(AppSettingsService::open(dir.path()).get().date_format, "MM/dd");
        assert!(service
            .update(AppSettingsPatchV1 {
                date_format: Some(String::new()),
                ..Default::default()
            })
            .unwrap()
            .date_format
            .is_empty());
        std::fs::write(dir.path().join(FILE_NAME), r#"{"dateFormat":"invalid"}"#).unwrap();
        assert!(AppSettingsService::open(dir.path()).get().date_format.is_empty());
    }

    #[test]
    fn memory_goes_with_the_provider_that_gathers_it() {
        let dir = tempfile::tempdir().unwrap();
        let service = AppSettingsService::open(dir.path());
        assert!(!service.get().remembers());
        assert!(service.update(AppSettingsPatchV1::remembering(true)).unwrap().remembers());
        service.forget_helper("another").unwrap();
        assert!(service.get().remembers());
        service.forget_helper("gone").unwrap();
        assert!(!service.get().remembers());
    }
}
#[test]
fn music_defaults_and_clamps_on_read_and_write() {
    let dir = tempfile::tempdir().unwrap();
    let defaults = AppSettingsService::open(dir.path()).get().music;
    assert!(defaults.autoplay_in_story && !defaults.allow_youtube_embed && !defaults.muted);
    assert_eq!((defaults.volume, defaults.fade_ms, defaults.duck_percent), (60, 800, 20));
    let loud = MusicSettingsV1 {
        volume: 255,
        fade_ms: u16::MAX,
        duck_percent: 110,
        ..defaults
    };
    std::fs::write(dir.path().join(FILE_NAME), serde_json::json!({"music":loud}).to_string()).unwrap();
    let service = AppSettingsService::open(dir.path());
    let loaded = service.get().music;
    assert_eq!((loaded.volume, loaded.fade_ms, loaded.duck_percent), (100, 3000, 100));
    assert_eq!(
        service
            .update(AppSettingsPatchV1 {
                music: Some(loud),
                ..Default::default()
            })
            .unwrap()
            .music,
        loaded
    );
}
