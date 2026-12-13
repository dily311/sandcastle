use std::collections::HashMap;

use serde::{de::DeserializeOwned, Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AppSetting {
    pub language: String,
    pub selected_preset: String,
    pub send_on_enter: bool,
    #[serde(default)]
    pub allow_external_media: bool,
    pub selected_api_profile: Option<String>,
    /// 전역 모델 (5-E-29-3, ADR-028 갱신): 자물쇠를 풀어 둔 대화가 전역 API에서 쓸 모델. None = API 프로필의 기본 모델.
    /// 전역 API를 바꾸면 화면이 비운다 (모델은 API에 딸린 이름)
    #[serde(default)]
    pub selected_model: Option<String>,
    /// 전역 추론 강도 (5-E-29-3): 자물쇠를 풀어 둔 대화가 쓴다. None·"auto" = 프리셋·공급자 기본
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    pub selected_character_id: Option<String>,
    pub selected_persona_id: String,
    // "이어하기" UX용. 실제 게임 실행 컨텍스트는 여전히 AppState.active_archive가 기준.
    pub last_played_game_id: Option<String>,
    /// 이전 폰 설정에서 AppPrompts.phone_mode로 옮길 값
    #[serde(default = "default_phone_mode_prompt", deserialize_with = "read_phone_mode_prompt")]
    #[specta(type = String)]
    pub phone_mode_prompt: String,
    /// 홈 화면 (사용자 꾸미기)
    #[serde(default)]
    pub home: HomeSetting,
    /// 앱을 켤 때 새 버전 확인 (GitHub Releases, 기본 꺼짐 — 1-E-2). 내려받기는 늘 사용자가 누른다
    #[serde(default)]
    pub check_updates_on_start: bool,
    /// 작업·사용량 상세 기록 보존 기간(일). None = 계속 보관(기본). 지난 상세는 일별 합계로 남긴다 (1-A-4)
    #[serde(default)]
    pub usage_retention_days: Option<u32>,
    /// 휴지통 사용 여부 (기본 켜짐. 끄면 삭제 시 바로 영구 삭제)
    #[serde(default = "default_true")]
    pub trash_enabled: bool,
    /// 휴지통 보존 기간(일). None = 계속 보관. 지난 것은 휴지통을 열거나 새로 지울 때 정리 (2-A-3)
    #[serde(default = "default_trash_retention_days")]
    pub trash_retention_days: Option<u32>,
    /// 대화 CG: `이름.png`·`이름-1.png`…을 키 `이름` 하나로 묶고 보일 때 그중 하나를 무작위로 (5-E-25, 기본 꺼짐)
    #[serde(default)]
    pub cg_group_variants: bool,
    /// 앱이 가려져 있을 때 띄우는 알림 (5-E-17·18, 늘 켜짐, 기기 전용)
    #[serde(default)]
    pub done_notify: DoneNotify,
    /// 앱 안 알림(토스트)의 표시 위치 (기본 위 가운데, 기기 전용 — 화면 크기마다 다름)
    #[serde(default)]
    pub toast_position: ToastPosition,
    /// AI 호출마다 보낸 프롬프트·받은 글을 이 기기에 남김 (5-E-20-6-7, 기본 꺼짐 — 프롬프트 전체가 디스크에 남음)
    #[serde(default)]
    pub ai_call_log: bool,
    /// 응답을 기다릴 때 보이는 타이핑 표시 (5-E-17-1)
    #[serde(default)]
    pub typing: TypingIndicator,
    /// 로어북(월드인포) 스캔 깊이·재귀 최대 깊이 설정
    #[serde(default)]
    pub world_info: WorldInfoSetting,
    /// 텍스트 카드 사용자 프레임 (카드 프레임 플러그인): 사용자가 쓴 HTML·CSS. 화면이 정화해 SVG 그림으로만 그린다
    #[serde(default)]
    pub card_frames: Vec<CardFrame>,
    /// 파티클 연출 (파티클 플러그인): 채팅 화면 맨 뒤에 깔리는 비·눈 같은 꾸밈
    #[serde(default)]
    pub particles: ParticleSetting,
}

/// 파티클 종류 (`season`은 날짜만 보고 화면이 고른다 — 실제 날씨는 쓰지 않음)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ParticleKind {
    #[default]
    Off,
    Season,
    Rain,
    Snow,
    Petals,
    Leaves,
    Fireflies,
    Meteors,
}

/// 파티클 세기
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ParticleIntensity {
    Light,
    #[default]
    Normal,
    Heavy,
}

/// 종류와 세기 한 쌍 (캐릭터별 값이 기본값을 덮는다)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ParticleChoice {
    pub kind: ParticleKind,
    pub intensity: ParticleIntensity,
}

/// 파티클 설정. 기본은 꺼짐
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ParticleSetting {
    /// 모든 캐릭터의 기본값
    pub default: ParticleChoice,
    /// 캐릭터 id별로 따로 고른 값
    pub by_character: HashMap<String, ParticleChoice>,
}

/// 텍스트 카드 사용자 프레임 하나. `html`의 `{{text}}`·`{{speaker}}`·`{{caption}}` 자리에 카드 글이 들어간다
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct CardFrame {
    pub id: String,
    pub name: String,
    pub html: String,
    pub css: String,
}

impl Default for CardFrame {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            html: "{{text}}".into(),
            css: String::new(),
        }
    }
}

/// 토스트 자리. 위 가운데가 기본 — 아래는 입력창·탐색 막대를, 오른쪽 위는 패널을 가릴 수 있음 (M96-1, M97-9)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ToastPosition {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    BottomCenter,
    BottomLeft,
    BottomRight,
}

/// 로어북(월드인포) 스캔 설정
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct WorldInfoSetting {
    /// 키워드를 탐색할 최근 메시지 수 (기본 10, 1~100)
    pub scan_depth: u32,
    /// 발동된 월드인포 항목의 내용에서 추가 키워드를 재귀 탐색할 최대 깊이 (0 = 재귀 없음, 1~10)
    pub max_recursion_depth: u32,
}

impl Default for WorldInfoSetting {
    fn default() -> Self {
        Self {
            scan_depth: 2,
            max_recursion_depth: 0,
        }
    }
}

/// 타이핑 표시 모양 (5-E-17-1)
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum TypingStyle {
    /// 깜빡이는 점 세 개 (예전 모양)
    #[default]
    Blink,
    /// 튀어 오르는 점 세 개
    Bounce,
    /// 점 없이 (글만, 글도 없으면 아무것도 안 보임)
    None,
    /// 사용자가 고른 그림·GIF (`image`, 없으면 깜빡이는 점) — 5-E-17-4
    Image,
}

/// 타이핑 표시 (5-E-17-1): 모양과 옆에 붙는 글
#[derive(Serialize, Deserialize, Debug, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TypingIndicator {
    pub style: TypingStyle,
    /// 점 옆의 글 (`{{char}}` = 캐릭터 이름, 비면 글 없음)
    pub text: String,
    /// 모양이 `Image`일 때 보일 그림 (앱 데이터 `themes/typing/`에 복사한 것, 5-E-17-4)
    pub image: Option<String>,
}

fn default_trash_retention_days() -> Option<u32> {
    Some(crate::service::data::trash::DEFAULT_RETENTION_DAYS)
}

/// 홈 화면: 보일 블록과 순서, 인사말, 내 글. 리소스를 쓰지 않는 화면이라 블록은 기본으로 보인다
#[derive(Serialize, Deserialize, Debug, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct HomeSetting {
    /// 앱을 열면 홈부터 (기본 꺼짐: 지금처럼 캐릭터 화면)
    pub start_on_home: bool,
    /// 인사말 (비우면 "안녕하세요, {{user}}"). {{user}} 사용 가능
    pub greeting: String,
    /// 보일 블록 id, 위에서부터 순서대로: continue / quick / favorites / games
    pub blocks: Vec<String>,
    /// 홈 화면에만 붙는 CSS (홈이 열려 있을 때만 적용)
    pub css: String,
}

impl Default for HomeSetting {
    fn default() -> Self {
        Self {
            start_on_home: false,
            greeting: String::new(),
            blocks: ["continue", "quick", "favorites", "games"].map(String::from).to_vec(),
            css: String::new(),
        }
    }
}

pub const DEFAULT_PHONE_MODE_PROMPT: &str = "[Phone messenger chat]
Write what {{char}} would actually type in this chat. Match the language, familiarity, rhythm and punctuation of the conversation with {{user}}. Let the relationship and recent messages shape the reply.
Respond to the latest exchange without recapping it. A short reaction, a practical detail or a follow-up can be enough. Use slang, emoji and pauses only when they fit the speaker. Do not end every reply with a question.
The participants are texting remotely. Rely only on what the speaker could know. Do not assume you can see the other person's face, actions or surroundings.
Each nonempty line is a separate message bubble. Keep one thought together and split only when the speaker would tap Send again. Never add narration, stage directions, timestamps or quotation marks around a message.
In a direct chat, omit speaker labels. Follow any separate group, speaker or special message format instructions for this room.";

const OLD_PHONE_MODE_PROMPT: &str = "[Phone messenger chat]
{{char}} and {{user}} are apart right now, chatting through a smartphone messenger.
- {{char}} replies briefly and naturally, like real messenger messages, in the language of the conversation.
- No descriptions of actions or expressions and no narration, only the message text that would actually be sent.
- To send several messages, separate them with line breaks.";

fn read_phone_mode_prompt<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let text = String::deserialize(d)?;
    Ok(if text == OLD_PHONE_MODE_PROMPT { default_phone_mode_prompt() } else { text })
}

fn default_phone_mode_prompt() -> String {
    DEFAULT_PHONE_MODE_PROMPT.to_string()
}

/// 알림 소리 방식
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum NotifySoundMode {
    /// OS 기본 알림음
    #[default]
    Default,
    /// 무음
    Mute,
    /// 사용자가 올린 오디오 파일 (없으면 OS 기본 알림음)
    Custom,
}

fn default_true() -> bool {
    true
}

/// 알림 종류별 켬/끔 (5-C-5). 기본은 모두 켬 (전에 하던 그대로)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyKinds {
    /// AI 응답 도착 (대화·게임)
    pub reply: bool,
    /// 작업 완료 (그림·요약·메모리 색인·대필·각본가·가져오기/내보내기 등)
    pub task: bool,
    /// 실패 (동기화·가져오기 실패 등)
    pub failure: bool,
    /// 동기화 완료
    pub sync: bool,
}

impl Default for NotifyKinds {
    fn default() -> Self {
        Self {
            reply: true,
            task: true,
            failure: true,
            sync: true,
        }
    }
}

/// 조용한 시간 (5-C-5): 이 사이에는 알림을 띄우지 않는다. "HH:MM", 밤을 넘기면 (23:00~07:00) 다음 날까지
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuietHours {
    pub enabled: bool,
    pub start: String,
    pub end: String,
}

impl Default for QuietHours {
    fn default() -> Self {
        Self {
            enabled: false,
            start: "23:00".into(),
            end: "07:00".into(),
        }
    }
}

/// 알림 (5-E-17·18, 5-Q-1 일코모드). 늘 켜져 있고 종류별 켬/끔·조용한 시간으로만 줄인다
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct DoneNotify {
    /// 일코모드 (5-Q-1): 켜면 캐릭터 아바타·메시지 대신 사용자 커스텀 제목·본문·아이콘을 띄움. 꺼지면 캐릭터 아바타·메시지 표시
    #[serde(default)]
    pub disguise_mode: bool,
    /// 일코모드 알림 제목 (비면 앱 이름, `{{char}}` = 캐릭터/대상 이름)
    pub title: String,
    /// 일코모드 알림 본문 (비면 기본 완료 안내 문구, `{{char}}` = 캐릭터/대상 이름)
    #[serde(default)]
    pub disguise_body: String,
    /// 일코모드 알림 아이콘 그림 경로 (없으면 앱 아이콘)
    pub icon: Option<String>,
    /// 알림 소리 방식 (default / mute / custom)
    pub sound_mode: NotifySoundMode,
    /// 커스텀 알림음 파일 경로 (앱 데이터 `notify/sound/`에 복사한 것)
    pub sound_path: Option<String>,
    /// 커스텀 알림음 볼륨 (0.0 ~ 1.0, 기본 0.8)
    pub sound_volume: f32,
    /// 종류별 켬/끔 (5-C-5)
    pub kinds: NotifyKinds,
    /// 조용한 시간 (5-C-5)
    pub quiet: QuietHours,
}

impl Default for DoneNotify {
    fn default() -> Self {
        Self {
            disguise_mode: false,
            title: String::new(),
            disguise_body: String::new(),
            icon: None,
            sound_mode: NotifySoundMode::Default,
            sound_path: None,
            sound_volume: 0.8,
            kinds: NotifyKinds::default(),
            quiet: QuietHours::default(),
        }
    }
}

impl Default for AppSetting {
    fn default() -> Self {
        Self {
            language: String::new(),
            selected_preset: "default".into(),
            send_on_enter: false,
            allow_external_media: false,
            selected_api_profile: None,
            selected_model: None,
            reasoning_effort: None,
            selected_character_id: None,
            selected_persona_id: "default".into(),
            last_played_game_id: None,
            phone_mode_prompt: default_phone_mode_prompt(),
            home: HomeSetting::default(),
            usage_retention_days: None,
            trash_enabled: true,
            trash_retention_days: default_trash_retention_days(),
            check_updates_on_start: false,
            cg_group_variants: false,
            done_notify: DoneNotify::default(),
            toast_position: ToastPosition::default(),
            ai_call_log: false,
            typing: TypingIndicator::default(),
            world_info: WorldInfoSetting::default(),
            card_frames: Vec::new(),
            particles: ParticleSetting::default(),
        }
    }
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ColorSchema {
    Light,
    Dark,
    System,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSetting {
    pub mode: ColorSchema,
    pub select_theme: String,
    pub is_frameless: bool,
    pub accent_color: String,
    pub font_size: i64,
    /// 회색 톤 (Radix 회색 계열: slate, gray, mauve, sage, olive, sand)
    #[serde(default = "default_gray_tone")]
    pub gray_tone: String,
    /// CSS 스니펫 (옵시디언처럼 켜고 끄는 작은 CSS 조각)
    #[serde(default)]
    pub snippets: Vec<CssSnippet>,
    /// 앱 배경: 배경 목록의 파일 경로, 또는 "preset:<id>"(기본 그라데이션). 없으면 배경 없음
    #[serde(default)]
    pub background_image: Option<String>,
    /// 올려 둔 배경 이미지들 (앱 데이터 backgrounds/에 복사한 파일, GIF 가능). 테마 배경·이미지 카드가 같이 쓴다
    #[serde(default)]
    pub backgrounds: Vec<String>,
    /// 배경 위 화면의 불투명도 (0.3~1). 낮을수록 배경이 잘 보임
    #[serde(default = "default_background_opacity")]
    pub background_opacity: f32,
    /// 올려 둔 글꼴 (앱 데이터 fonts/에 복사한 파일). 앱에 글꼴을 넣어 두지 않으므로 목록은 사용자가 올린 것뿐
    #[serde(default)]
    pub fonts: Vec<UserFont>,
    /// UI 글꼴: `fonts` 중 하나의 파일 경로. 없으면 기본 글꼴
    #[serde(default)]
    pub app_font: Option<String>,
    /// 텍스트 글꼴 (대화 본문·읽기): `fonts` 중 하나의 파일 경로. 없으면 UI 글꼴을 따름
    #[serde(default)]
    pub text_font: Option<String>,
    /// 모노스페이스 글꼴 (코드·로그): `fonts` 중 하나의 파일 경로. 없으면 기본 모노스페이스
    #[serde(default)]
    pub mono_font: Option<String>,
    /// 대화 화면 표시 설정 (시각·프로필 그림·멀티 프로필 그림·아바타 프레임)
    #[serde(default)]
    pub chat: ThemeChatSetting,
}

/// 프로필 이미지 UI 표시 형식 (none, 사각형, 정사각형, 원, 커스텀)
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum AvatarFrameShape {
    None,
    Rect,
    Square,
    #[default]
    Circle,
    Custom,
}

/// 대화 메시지 UI 스타일 (문서 / 말풍선 / 메신저 p태그 말풍선)
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum MessageStyle {
    #[default]
    Document,
    Bubble,
    Messenger,
}

/// 대화 화면 표시 설정 (테마 설정과 사용자 커스텀 테마에서 함께 사용)
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeChatSetting {
    pub show_timestamps: bool,
    pub show_avatars: bool,
    pub show_multi_char_avatars: bool,
    /// 메시지 UI 스타일 (document / bubble / messenger)
    pub message_style: MessageStyle,
    /// 메시지 옆에 모델명을 텍스트로 표시
    pub show_model_name: bool,
    /// 메시지별 토큰 수 표시
    pub show_tokens: bool,
    /// 캐릭터 프로필 표시 형식 (none/rect/square/circle/custom)
    pub char_avatar_frame: AvatarFrameShape,
    /// 캐릭터 커스텀 프레임 이미지 경로
    pub char_avatar_frame_image: Option<String>,
    /// 유저 페르소나 프로필 표시 형식 (none/rect/square/circle/custom)
    pub user_avatar_frame: AvatarFrameShape,
    /// 유저 페르소나 커스텀 프레임 이미지 경로
    pub user_avatar_frame_image: Option<String>,
}

impl Default for ThemeChatSetting {
    fn default() -> Self {
        Self {
            show_timestamps: true,
            show_avatars: true,
            show_multi_char_avatars: false,
            message_style: MessageStyle::Document,
            show_model_name: false,
            show_tokens: false,
            char_avatar_frame: AvatarFrameShape::Circle,
            char_avatar_frame_image: None,
            user_avatar_frame: AvatarFrameShape::Circle,
            user_avatar_frame_image: None,
        }
    }
}

/// 올린 글꼴 한 개
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UserFont {
    /// 앱 데이터 fonts/ 안의 파일 경로
    pub path: String,
    /// 목록에 보일 이름 (올릴 때의 파일 이름)
    pub name: String,
}

fn default_background_opacity() -> f32 {
    0.82
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CssSnippet {
    pub id: String,
    pub name: String,
    pub css: String,
    pub enabled: bool,
}

fn default_gray_tone() -> String {
    "slate".into()
}

impl Default for ThemeSetting {
    fn default() -> Self {
        Self {
            mode: ColorSchema::System,
            select_theme: "default".into(),
            is_frameless: true,
            accent_color: "#8b85f9".into(),
            font_size: 16,
            gray_tone: default_gray_tone(),
            snippets: vec![],
            background_image: None,
            backgrounds: vec![],
            background_opacity: default_background_opacity(),
            fonts: vec![],
            app_font: None,
            text_font: None,
            mono_font: None,
            chat: ThemeChatSetting::default(),
        }
    }
}

/// 테마 색: 화면 모드별로 덮어쓸 CSS 변수 ("--bg" → "#ffffff"). 비어 있으면 앱 기본값
#[derive(Serialize, Deserialize, Debug, Clone, Default, specta::Type)]
pub struct ThemeColors {
    #[serde(default)]
    pub light: HashMap<String, String>,
    #[serde(default)]
    pub dark: HashMap<String, String>,
}

#[derive(Serialize, Deserialize, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CssThemeMeta {
    #[serde(default, skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub filename: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    /// 목록 카드 미리보기용
    #[serde(default)]
    pub colors: ThemeColors,
}

// 2. 기존 저장/Tauri 통신용 전체 구조체
#[derive(Serialize, Deserialize, Debug, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CssTheme {
    #[serde(default, skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub filename: String,
    pub name: String,
    pub author: String,
    pub version: String,
    /// 직접 쓰는 CSS (색 편집으로 부족할 때)
    #[serde(default)]
    pub css_content: String,
    #[serde(default)]
    pub colors: ThemeColors,
    /// 이 테마를 고르면 쓸 강조색 (팔레트 id 또는 #rrggbb). 없으면 설정을 따름 (5-E-14)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    /// 이 테마를 고르면 쓸 회색 톤. 없으면 설정을 따름
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gray_tone: Option<String>,
    /// 이 테마를 고르면 쓸 대화 화면 표시 설정. 없으면 설정을 따름
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<ThemeChatSetting>,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type, Default)]
pub struct FeatureSetting {
    pub feature: HashMap<String, bool>,
}

impl FeatureSetting {
    /// 위젯 창을 열어 둘지: 위젯이 켜져 있고 하위 기능(widget.*)이 하나라도 켜져 있을 때.
    /// 하위 기능 값이 하나도 없으면(처음 켬) 위젯 창이 기본값을 등록하도록 연다
    pub fn widget_window_wanted(&self) -> bool {
        if !self.feature.get("widget").copied().unwrap_or(false) {
            return false;
        }
        let mut subs = self.feature.iter().filter(|(k, _)| k.starts_with("widget.")).peekable();
        subs.peek().is_none() || subs.any(|(_, on)| *on)
    }
}

// ---------------------------------------------------------
// 코어 플러그인 설정 (번역 · 음성 · 이미지 생성). 켜짐/꺼짐은 FeatureSetting, 세부 설정은 여기.
// ---------------------------------------------------------
#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PluginSetting {
    pub translate: TranslateSetting,
    pub tts: TtsSetting,
    pub image_gen: ImageGenSetting,
    pub phone: PhoneSetting,
    /// 앱 프롬프트 (사용자가 고친 것만, 비우면 기본값 — service::app_prompts)
    #[serde(default)]
    pub prompts: AppPrompts,
    /// 폴더 동기화 (2-C) — 경로가 기기마다 달라 기기 전용 (settings_scope)
    #[serde(default)]
    pub sync: SyncSetting,
    /// 메시지 linter 규칙 (3-B, ADR-014). 켜짐/꺼짐은 코어 플러그인 `lint`(기본 꺼짐)
    #[serde(default)]
    pub lint: LintSetting,
    /// 메모리 임베딩 검색 (3-C, ADR-015) — 기기 전용
    #[serde(default)]
    pub memory: MemorySetting,
    /// 메모리 확장: 대화 요약 (3-D, ADR-016) — 기기 전용
    #[serde(default)]
    pub summary: SummarySetting,
    /// 구조화 기억 그래프 (5-P, ADR-042) — 기기 전용 (기본 꺼짐)
    #[serde(default)]
    pub memory_graph: MemoryGraphSetting,
    /// 자동 재생성 (3-B-4, ADR-017) — 기기 전용
    #[serde(default)]
    pub rewrite: RewriteSetting,
    /// 대필 (5-D, ADR-018) — 기기 전용
    #[serde(default)]
    pub ghost: GhostSetting,
    /// 빠른 답장 세트 (5-E-20-5-3, ADR-025) — 같이 씀. 켜짐/꺼짐은 코어 플러그인 `slash`
    #[serde(default)]
    pub quick_reply: QuickReplySetting,
    /// 상태창·변수 (5-F-4, ADR-029) — 기기 전용
    #[serde(default)]
    pub status: StatusSetting,
    /// 스케줄 (ADR-038 ①). 켜짐/꺼짐은 코어 플러그인 `schedule`, 일과 만들기 프롬프트는 앱 프롬프트 `schedule`
    #[serde(default)]
    pub schedule: ScheduleSetting,
    /// 폰 SNS (5-M-2, ADR-040). 켜짐/꺼짐은 코어 플러그인 `phone` (5-M-7)
    #[serde(default)]
    pub sns: SnsSetting,
}

/// 폰 SNS 옵션
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SnsSetting {
    /// 새로고침 한 번의 게시물 수 (5~15)
    pub feed_count: u32,
    /// 새로고침 때 모든 게시물 그림을 그림 (5-M-2-4). 기본 꺼짐 — 이미지 자동 생성이 켜졌을 때만 쓰임, 게시물마다 이미지 요금
    pub draw_all: bool,
    /// 새로고침·답글·반응을 조립할 프리셋 (5-M-11). 비우면 기본 SNS 프리셋 `sns`
    pub preset_id: Option<String>,
    /// SNS(SNS·X·인터넷)에 쓸 API (M47-3). 비우면 폰 대화와 같은 API
    pub api_profile_id: Option<String>,
    /// SNS 모델 (비우면 그 API의 기본 모델). API를 정했을 때만 쓴다
    pub model: String,
}

impl Default for SnsSetting {
    fn default() -> Self {
        Self {
            feed_count: 10,
            draw_all: false,
            preset_id: None,
            api_profile_id: None,
            model: String::new(),
        }
    }
}

/// 스케줄 플러그인 옵션
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduleSetting {
    /// 대화 중 AI가 일과를 고침 (ADR-038 ⑤): 오늘 잠깐 바꾸기, 생활이 바뀌면 주간 일과. 기본 꺼짐
    pub ai_edit: bool,
    /// 대화 중 AI가 약속을 기록 (5-O-6-3, ADR-041 ⑥): 약속을 정하면 응답 끝 태그. 기본 꺼짐 (응답마다 지시 토큰)
    pub ai_appointments: bool,
    /// AI 일과 만들기(혼자·출연진 단체)의 출력 한도 토큰. 단체 일과는 길어서 기본 20000
    pub gen_max_tokens: u32,
}

impl ScheduleSetting {
    pub const DEFAULT_GEN_MAX_TOKENS: u32 = 20_000;
    pub const MIN_GEN_MAX_TOKENS: u32 = 1_000;
    pub const MAX_GEN_MAX_TOKENS: u32 = 128_000;

    /// 저장된 값을 허용 범위로 자른 출력 한도
    pub fn gen_max_tokens(&self) -> u32 {
        self.gen_max_tokens.clamp(Self::MIN_GEN_MAX_TOKENS, Self::MAX_GEN_MAX_TOKENS)
    }
}

impl Default for ScheduleSetting {
    fn default() -> Self {
        Self {
            ai_edit: false,
            ai_appointments: false,
            gen_max_tokens: Self::DEFAULT_GEN_MAX_TOKENS,
        }
    }
}

/// 상태창·변수 플러그인 설정
#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct StatusSetting {
    /// AI가 대화 변수를 읽고 바꾸기 (5-F-4-4, 기본 꺼짐). 켜면 변수 규칙과 지금 값이 프롬프트에 들어가 응답마다 토큰이 는다
    pub ai_vars: bool,
}

/// 빠른 답장: 입력칸 위 버튼. 누르면 `/`로 시작하는 글은 스크립트로 실행, 아니면 보내거나 입력칸에 넣음
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickReplySetting {
    /// 예전(5-E-20-5-3) 자리. 지금은 DB(quick_reply_sets)에 두고, 처음 목록을 읽을 때 옮긴 뒤 비운다
    pub sets: Vec<LegacyQuickReplySet>,
    /// 슬래시 스크립트 한 번 실행에서 AI를 부를 수 있는 횟수 (1~50, ADR-025 5-E-20-6-0)
    pub ai_limit: u32,
    /// 전역 변수 (/setglobalvar, 기기 사이에 같이 씀)
    pub globals: std::collections::BTreeMap<String, String>,
}

impl Default for QuickReplySetting {
    fn default() -> Self {
        Self {
            sets: vec![],
            ai_limit: 5,
            globals: Default::default(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LegacyQuickReplySet {
    pub id: String,
    pub name: String,
    /// 대화에서 고르지 않았을 때 모든 대화에 보임
    pub enabled: bool,
    /// 스크립트가 아닌 글: true면 바로 보냄(AI 답장 요금), false면 입력칸에 넣기만
    pub auto_send: bool,
    pub items: Vec<QuickReply>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickReply {
    pub id: String,
    pub label: String,
    /// 보낼 글 또는 슬래시 스크립트
    pub message: String,
    /// 버튼 줄에 보이지 않음 (스크립트에서만 쓰는 것)
    pub hidden: bool,
}

/// 대필 설정. 켜짐/꺼짐은 코어 플러그인 `ghostwrite`(기본 꺼짐)
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct GhostSetting {
    /// 대필에 쓸 API (비우면 그 대화의 API)
    pub api_profile_id: Option<String>,
    /// 대필에 쓸 모델 (비우면 그 API의 기본 모델. 대필 API를 따로 정했을 때만 쓴다, ADR-020)
    pub model: String,
    /// short / medium / long
    pub length: String,
    /// 추가 지침 한 줄 (300자까지)
    pub guide: String,
    /// 펜 버튼을 누르면 초안 작성 없이 바로 AI에게 요청 (한 번 누르면 한 번의 요금)
    pub send_without_draft: bool,
}

impl Default for GhostSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: String::new(),
            length: "medium".into(),
            guide: String::new(),
            send_without_draft: false,
        }
    }
}

/// 자동 재생성 설정 (기기 전용). 코어 플러그인 `lint` 안의 유료 자동 옵션(기본 꺼짐, 켜는 것이 동의).
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct RewriteSetting {
    /// 자동 재생성 활성화 여부 (기본 꺼짐 — 켜면 걸릴 때마다 응답 하나의 요금이 더 듦, 기기 전용)
    #[serde(default)]
    pub enabled: bool,
    /// 한 응답에 자동으로 더 만드는 최대 횟수 (기본 1, 안전상 3까지) — 한 번마다 응답 하나의 요금
    pub max_attempts: u32,
    /// 아래 금지어가 응답에 나오면 다시 쓰기. 메시지 linter의 금지어 목록과는 따로다(linter는 표시·지우기, 여기는 다시 만들기)
    pub banned: bool,
    /// 자동 재생성의 금지어 목록 (대소문자 구분 없음, 100개까지)
    pub banned_words: Vec<String>,
    /// 단어 반복 오류가 걸리면 다시 쓰기
    pub stuck: bool,
}

impl Default for RewriteSetting {
    fn default() -> Self {
        Self {
            enabled: false,
            max_attempts: 1,
            banned: true,
            banned_words: vec![],
            stuck: true,
        }
    }
}

/// 대화 요약 설정. 켜짐/꺼짐은 코어 플러그인 `memory` + 방식 `Simple`
#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SummarySetting {
    /// 요약에 쓸 API 프로필 (비우면 그 대화가 쓰는 API)
    pub api_profile_id: Option<String>,
    /// 요약에 쓸 모델 (비우면 그 API의 기본 모델. 요약 API를 따로 정했을 때만 쓴다, ADR-020)
    pub model: String,
}

/// 메모리 플러그인 동작 방식: 간단(대화 요약) / 고급(기억 그래프 + 조각 요약 + 뜻 검색)
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum MemoryMode {
    /// 간단: 프롬프트 창 밖으로 밀린 대화를 줄거리로 요약
    #[default]
    Simple,
    /// 고급: N개마다 조각 요약·추출, 구조화 기억 그래프, 임베딩 뜻 검색
    Advanced,
}

/// 메모리 플러그인 공통·임베딩 검색 설정. API 프로필·모델·방식은 기기마다 다르므로 통째로 기기 전용
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MemorySetting {
    /// 기억 방식: 간단(대화 요약) / 고급(기억 그래프 + 조각 요약 + 뜻 검색)
    pub mode: MemoryMode,
    /// 임베딩에 쓸 API 프로필 (비우면 색인·검색을 할 수 없음 — 앱이 고른 채팅 API를 몰래 쓰지 않는다)
    pub api_profile_id: Option<String>,
    /// 임베딩 모델 이름 (사용자가 입력. 앱은 모델·가격을 내장하지 않음)
    pub model: String,
    /// 줄일 차원 (지원하는 모델만). 비우면 모델 기본
    pub dimensions: Option<u32>,
    /// 한 번 색인에서 임베딩할 최대 토큰(추정). 넘으면 한 번 더 확인
    pub token_cap: u32,
    /// 문서·질의 앞에 붙일 글 (e5의 "passage: "/"query: " 같은 모델용)
    pub doc_prefix: String,
    pub query_prefix: String,
    /// 보낼 때 관련된 지난 대화를 프롬프트에 넣기 (3-C-5). 보낼 때마다 임베딩 1회가 자동 실행으로 듦 — 기본 꺼짐
    pub auto_recall: bool,
    /// 넣는 글의 토큰 상한
    pub recall_tokens: u32,
    /// 최대 chunk 수
    pub recall_top_k: u32,
    /// 어디서 찾나: "conversation"(이 대화) / "character"(같은 캐릭터의 대화) / "all"(전체)
    pub recall_scope: String,
    /// 요약·기억 글을 쓸 언어 (`app_prompts::SUMMARY_LANGUAGES` 중 하나). 비우거나 목록 밖이면 대화와 같은 언어
    pub summary_language: String,
    /// 요약·기억 추출 요청에 캐릭터 설명을 함께 보낼지 (입력 토큰이 늘어 기본 꺼짐)
    pub summary_send_character: bool,
    /// 요약·기억 추출 요청에 페르소나 설명을 함께 보낼지
    pub summary_send_persona: bool,
    /// 요약·기억 추출 요청에 월드인포(상시 항목 + 요약할 글에서 키워드가 맞은 항목)를 함께 보낼지
    pub summary_send_world_info: bool,
    /// 대화별 프로필 (5-P-12): 요약할 때 같은 호출에서 캐릭터·페르소나의 "지금 상태" 프로필을 대화마다 고쳐 씀
    pub profile_update: bool,
    /// 대화별 프로필을 원본 설명 자리에 바꿔 넣을지 (끄면 대화 기록 바로 앞 블록 — 캐시 유지)
    pub profile_replace: bool,
    /// AI 메모 (M49): 답변을 쓰는 AI가 전환점·목표·규칙에서만 `<note>`를 남긴다. 추가 호출 없음, 기본 꺼짐. 일반 대화만
    pub ai_notes: bool,
    /// 챕터 자동 나누기 (M53): 요약할 때 같은 호출에서 장면이 바뀐 곳과 챕터 제목을 받아 메시지에 붙임. 기본 꺼짐
    pub auto_chapters: bool,
    /// 관계도 스냅샷 (M60): 고급 기억의 조각 요약과 같은 호출에서 그 시점의 인물 관계도를 받아 조각에 붙임. 기본 꺼짐
    pub relation_snapshots: bool,
    /// 요약·기억 추출 호출 한 번의 출력 토큰 상한 (길면 잘려서 사용자가 늘릴 수 있게). 대화별 프로필을 받으면 그만큼 더한다
    pub summary_output_tokens: u32,
}

impl Default for MemorySetting {
    fn default() -> Self {
        Self {
            mode: MemoryMode::Simple,
            api_profile_id: None,
            model: String::new(),
            dimensions: None,
            token_cap: 200_000,
            doc_prefix: String::new(),
            query_prefix: String::new(),
            auto_recall: false,
            recall_tokens: 1500,
            recall_top_k: 4,
            recall_scope: "character".into(),
            summary_language: String::new(),
            summary_send_character: false,
            summary_send_persona: false,
            summary_send_world_info: false,
            profile_update: false,
            profile_replace: false,
            ai_notes: false,
            auto_chapters: false,
            relation_snapshots: false,
            summary_output_tokens: crate::service::memory::reference::DEFAULT_OUTPUT_TOKENS,
        }
    }
}

/// 구조화 기억 그래프 설정 (5-P, ADR-042). API·자동 추출 스위치는 기기 전용.
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MemoryGraphSetting {
    /// 추출에 쓸 API 프로필 (비우면 대화/전역 API)
    pub api_profile_id: Option<String>,
    /// 추출에 쓸 모델 오버라이드 (비우면 프로필 기본 모델)
    pub model: String,
    /// 로컬 소형 모델 단순 추출 모드 (단순 create 목록 + 임베딩 규칙 reinforce)
    pub local_simple_mode: bool,
    /// 자동 추출 및 기본 수동 추출 시 미확정으로 제외할 최근 메시지 수 (기본 4 = 2왕복)
    pub confirm_tail: u32,
    /// 백그라운드 자동 추출 스위치 (기본 꺼짐)
    pub auto_extract: bool,
    /// 모델·언어별 임베딩 임계값 프로필
    pub thresholds: crate::service::memory_graph::EmbeddingThresholds,
    /// 임베딩·추출 실행 모드 (로컬만 / 외부 API만 / 로컬 임베딩+외부 추출, 5-P-6)
    #[serde(default)]
    pub embedding_mode: crate::adapter::local_embed::EmbeddingMode,
    /// 2차 온디바이스 로컬 임베딩 설정 (옵트인, 기본 미설치, 5-P-6)
    #[serde(default)]
    pub local_embed: crate::adapter::local_embed::LocalEmbedConfig,
    /// 요약 주기 N: 확정됐고 요약 안 된 메시지가 이만큼 쌓이면 자동 요약·추출 (4..=50, 기본 10)
    pub summary_every: u32,
    /// 회상 노드에 근거 원문 인용을 붙이는 범위
    pub recall_quotes: RecallQuoteMode,
    /// 요약된 뒤에도 원문으로 남길 최근 메시지 수 (M81, 0..=40, 기본 8). 요약이 막 돈 직후에도 직전 장면의 말투·감정선이 원문으로 남는다
    pub keep_raw_messages: u32,
    /// 줄거리 블록 아래에 지금 유효한 장소·물건 기억을 '지금 상태'로 붙이기 (M86, 기본 꺼짐)
    pub state_snapshot: bool,
}

/// 회상 근거 원문 인용 (plans/memory-merge-plan.md P7)
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RecallQuoteMode {
    Off,
    /// 약속·관계·선호 타입이거나 핀·잠금 노드만
    #[default]
    Important,
    All,
}

impl MemoryGraphSetting {
    /// 요약 주기 (범위 밖 저장값 방어)
    pub fn summary_every(&self) -> usize {
        self.summary_every.clamp(4, 50) as usize
    }
    /// 요약돼도 원문으로 남길 최근 메시지 수 (범위 밖 저장값 방어)
    pub fn keep_raw(&self) -> usize {
        self.keep_raw_messages.min(40) as usize
    }
}

impl Default for MemoryGraphSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: String::new(),
            local_simple_mode: false,
            confirm_tail: 4,
            auto_extract: false,
            thresholds: crate::service::memory_graph::EmbeddingThresholds::default(),
            embedding_mode: crate::adapter::local_embed::EmbeddingMode::default(),
            local_embed: crate::adapter::local_embed::LocalEmbedConfig::default(),
            summary_every: 10,
            recall_quotes: RecallQuoteMode::Important,
            keep_raw_messages: 8,
            state_snapshot: false,
        }
    }
}

/// linter 규칙 하나의 동작
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum LintMode {
    Off,
    /// 표시만: 글은 그대로 두고 메시지 아래에 알림
    #[default]
    Report,
    /// 자동 고침: 고치고 원문을 meta에 남김 (되돌리기 가능)
    Fix,
}

/// 응답 본문에 섞여 나온 추론(`<think>`·`<thinking>`·`<reasoning>`, 여는 태그 없이 앞에서 `</think>`로 끝나는 글) 처리 (M59)
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningLint {
    #[default]
    Off,
    /// 지운다
    Remove,
    /// `<think>…</think>`로 감싸 화면에서 접어 보인다 (AI에는 보내지 않음)
    Fold,
}

/// 메시지 linter 규칙 (요금 없이 앱 안에서 도는 것만 — 3-B-2). 글자 수 규칙은 표시만 할 수 있다
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct LintSetting {
    /// 닫히지 않은 태그·따옴표·마크다운(코드 펜스·`**`·`*`)
    pub unclosed: LintMode,
    /// 같은 문단 반복
    pub repeat: LintMode,
    /// 단어 반복 오류: 같은 말을 끝없이 되풀이하는 고장 (고치면 두 번까지만 남김)
    pub stuck: LintMode,
    /// 내 대사를 AI가 대신 쓴 줄(`이름: …`)
    pub impersonate: LintMode,
    /// 금지어
    pub banned: LintMode,
    pub banned_words: Vec<String>,
    /// 글자 수 범위 (레거시 필드 — 미사용)
    pub length: LintMode,
    /// 0 = 제한 없음
    pub min_chars: u32,
    pub max_chars: u32,
    /// 변형 따옴표(“ ” ‶ ″ ‘ ’ ′ 등)를 직선 따옴표(" ')로 통일
    pub straight_quotes: bool,
    /// 말줄임표(... / …… 등)를 …로 통일
    pub normalize_ellipsis: bool,
    /// 마크다운 기호 통일 (__→**, _→*, 목록 * / + → -, 구분선 → ---, ##제목 → ## 제목)
    pub normalize_markdown: bool,
    /// 강조 기호 안쪽 공백 제거 (* 안녕 * → *안녕*, ** 굵게 ** → **굵게**)
    pub trim_emphasis_spaces: bool,
    /// 줄 끝 공백 제거 및 3줄 이상 연속 빈 줄 축소
    pub normalize_whitespace: bool,
    /// 본문에 섞인 추론 (M59): 끔 / 지우기 / 접기
    pub reasoning: ReasoningLint,
}

impl Default for LintSetting {
    fn default() -> Self {
        Self {
            unclosed: LintMode::Fix,
            repeat: LintMode::Fix,
            stuck: LintMode::Fix,
            impersonate: LintMode::Fix,
            banned: LintMode::Off,
            banned_words: vec![],
            length: LintMode::Off,
            min_chars: 0,
            max_chars: 0,
            straight_quotes: false,
            normalize_ellipsis: false,
            normalize_markdown: false,
            trim_emphasis_spaces: false,
            normalize_whitespace: false,
            reasoning: ReasoningLint::Off,
        }
    }
}

/// 폴더 동기화 설정 (CLAUDE.md 2-C, ADR-011)
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncSetting {
    /// 동기화 폴더 (OneDrive·Dropbox처럼 이미 쓰는 동기화 앱의 폴더 안). 없으면 폴더 동기화를 하지 않음
    pub folder: Option<String>,
    /// 자동 동기화 (기본 꺼짐): 앱을 켤 때 한 번, 그 뒤 interval_minutes마다
    pub auto: bool,
    pub interval_minutes: u32,
    /// 지금 동기화·자동 동기화가 쓸 저장소: "folder" / "drive" (2-D)
    pub target: String,
    /// 연결한 구글 계정 (화면 표시용. 토큰은 keyring에만)
    pub drive_email: Option<String>,
    /// Android: Wi-Fi(요금이 들지 않는 연결)에서만 자동 동기화, 직접 누를 때는 먼저 묻기 (기본 켜짐)
    pub wifi_only: bool,
}

impl Default for SyncSetting {
    fn default() -> Self {
        Self {
            folder: None,
            auto: false,
            interval_minutes: 30,
            target: "folder".into(),
            drive_email: None,
            wifi_only: true,
        }
    }
}

/// 앱이 AI에 보내는 고정 지시문. 자리마다 사용자가 여러 개 만들어 두고 하나를 고른다 (고르지 않으면 기본값)
#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct AppPrompts {
    /// 번역 지시 ({{lang}} = 옮길 언어)
    pub translate: PromptSlot,
    /// 장면 → 그림 프롬프트 쓰기
    pub image_prompt: PromptSlot,
    /// 장면 → NovelAI 태그 쓰기
    pub image_prompt_nai: PromptSlot,
    /// 대화의 캐릭터 이미지(<cg>) 규칙 ({{img_keys}} = 키 목록 — 예전 {{keys}}도 됨, {{char}} = 캐릭터)
    pub chat_images: PromptSlot,
    /// 이미지 자동 생성: 글쓰기 AI에게 응답 끝 <image> 그림 프롬프트를 쓰게 하는 지시
    pub auto_image: PromptSlot,
    /// 게임 대화 규칙 (한 줄에 하나)
    pub game_rules: PromptSlot,
    /// 씬 입력(서술자) 규칙 (한 줄에 하나)
    pub scene_rules: PromptSlot,
    /// 대화 요약 지시 ({max} = 요약 최대 토큰, {{summary_lang}} = 요약 언어)
    pub summary: PromptSlot,
    /// 다인봇 지시 ({{names}} = 등장인물 이름). 프리셋 블록의 {{multi_char}} 자리에
    pub multi_char: PromptSlot,
    /// AI 변수 규칙 ({{var_list}} = 변수 목록·지금 값). 프리셋 블록의 {{vars}} 자리에
    pub vars: PromptSlot,
    /// 대필 기본 지시문 ({{user}} = 내 이름, {{char}} = 상대 이름, {{length}} = 길이)
    pub ghost: PromptSlot,
    /// 폰 메신저의 기본 대화 방식
    pub phone_mode: PromptSlot,
    /// 폰 메신저 프로필 AI 꾸미기 지시문 ({{char}} = 캐릭터 이름)
    pub phone_profile: PromptSlot,
    /// 폰 대화가 매 턴 받는 지금 폰 시각 ({{now}} = "YYYY-MM-DD (요일) HH:MM", {{char}}·{{user}})
    pub phone_clock: PromptSlot,
    /// 폰 SNS 피드 새로고침 지시 — 인스타그램 (5-M-2-2, {{owner}}·{{count}})
    pub sns_instagram: PromptSlot,
    /// 폰 SNS 답글 지시 — 인스타그램 (5-M-2-5, {{author}}·{{owner}})
    pub sns_reply: PromptSlot,
    /// 폰 SNS 반응 지시 — 인스타그램 (5-M-2-5, {{owner}})
    pub sns_react: PromptSlot,
    /// 폰 SNS 피드 새로고침 지시 — X(구 트위터) ({{owner}}·{{count}})
    pub sns_x: PromptSlot,
    /// 폰 SNS 답글 지시 — X ({{author}}·{{owner}})
    pub sns_x_reply: PromptSlot,
    /// 폰 SNS 반응 지시 — X ({{owner}})
    pub sns_x_react: PromptSlot,
    /// 폰 인터넷(스레딕) 스레드 새로고침 지시 ({{owner}}·{{count}})
    pub sns_threadic: PromptSlot,
    /// 폰 인터넷(스레딕) 레스 답글 지시 ({{owner}}·{{title}})
    pub sns_threadic_reply: PromptSlot,
    /// 폰 인터넷(스레딕) 새 스레드 반응 지시 ({{owner}})
    pub sns_threadic_react: PromptSlot,
    /// AI 한 주 일과 만들기 (ADR-038 ④, {{char}} = 캐릭터 이름, {{description}} = 캐릭터 설명)
    pub schedule: PromptSlot,
    /// 다인봇 출연진 단체 AI 한 주 일과 만들기 ({{world}} = 세계관 설명, {{characters}} = 출연진 목록)
    pub schedule_group: PromptSlot,
    /// 폰 ↔ 대화 연결 (5-H-8): 일반 대화가 받는 연결된 폰 대화의 글 틀. 프리셋 블록의 {{phone_link}} 자리에
    /// ({{link_me}}·{{link_them}} = 폰 쪽 두 사람, {{link_summary}}·{{link_messages}}·{{link_last}}·{{link_clock}})
    pub phone_link_phone: PromptSlot,
    /// 폰 ↔ 대화 연결 (5-H-8): 폰 대화가 받는 연결된 일반 대화의 글 틀 (같은 자리표시, {{link_clock}}은 비어 있음)
    pub phone_link_chat: PromptSlot,
    /// SNS ↔ 메신저 (M48-12): 메신저 답장이 받는 그 상대의 최근 SNS 활동 머리말 ({{link_me}}·{{link_them}})
    pub sns_link_messenger: PromptSlot,
    /// SNS ↔ 메신저 (M48-12): SNS 새로고침이 받는 계정별 최근 메신저 대화 머리말 ({{owner}})
    pub sns_link_feed: PromptSlot,
    /// 메신저 보낸 시각 (M61): 기록의 메시지 앞에 붙은 [MM-DD HH:MM] 시각을 알려 주는 지시 (영어 기본값)
    pub phone_message_times: PromptSlot,
    /// 폰 단체 채팅방 (M68): 멤버 여럿이 `이름: 메시지` 줄로 답하게 하는 지시 ({{names}}·{{user}}, 영어 기본값)
    pub phone_group_chat: PromptSlot,
    /// 폰 단체 채팅방에서 나를 뺐을 때 (M69): 멤버끼리 대화하고 나는 읽기만 ({{names}}·{{user}}, 영어 기본값)
    pub phone_group_watch: PromptSlot,
    /// 폰 채팅방 초대 (AI가 초대): `<invite>이름</invite>` 줄로 다른 사람을 부르게 하는 지시 ({{char}}·{{names}}, 영어 기본값)
    pub phone_invite: PromptSlot,
    /// 대화방 폰의 만나기 제안 지시 (M127, `[[scene:meet]]`, 영어 기본값)
    pub phone_scene_meet: PromptSlot,
    /// 일반 대화의 문자를 연결된 폰으로 보내는 지시 (M127, `<sms from>`·`[[scene:text]]`, 영어 기본값)
    pub phone_story_texts: PromptSlot,
    /// 폰에서 만나서 이어갈 때 일반 대화 첫 응답 지시 (M127, 영어 기본값)
    pub phone_meeting: PromptSlot,
    /// 엿보기 요약 지시 (5-H-9): 요약이 켜지고 연결된 폰 방의 엿보기에만
    pub peek_summary: PromptSlot,
    /// 연결 글에서 엿보기 한 턴 대신 들어가는 한 줄 ({{peek_summary}} = 그 턴의 요약)
    pub peek_summary_line: PromptSlot,
    /// 기억 그래프 구조화 추출 시스템 지시 (5-P-9, 영어 기본값, {{summary_lang}} = 요약 언어)
    pub memory_graph_extract: PromptSlot,
    /// 기억 그래프 정적(핀/공유) 블록 헤더 (5-P-9, 영어 기본값)
    pub memory_graph_static_header: PromptSlot,
    /// 기억 그래프 동적 회상 블록 헤더 (5-P-9, 영어 기본값)
    pub memory_graph_recall_header: PromptSlot,
    /// 고급 기억 조각 요약·롤업 지시 (영어 기본값, {{summary_lang}} = 요약 언어)
    pub memory_graph_summarize: PromptSlot,
    /// 고급 기억 줄거리 블록 헤더 (영어 기본값)
    pub memory_graph_story_header: PromptSlot,
    /// 고급 기억 '지금 상태'(장소·물건) 머리말 (M86, 영어 기본값)
    pub memory_graph_state_header: PromptSlot,
    /// 고급 기억 줄거리(롤업)만 다시 쓰기 지시 (M90, 영어 기본값, {{summary_lang}})
    pub memory_graph_rollup_rewrite: PromptSlot,
    /// 요약·기억 추출에 함께 보내는 참고 자료(캐릭터·페르소나·월드인포) 머리말 (영어 기본값)
    pub memory_reference_header: PromptSlot,
    /// 프로필을 고쳐 써야 하는지만 묻는 지시 (M82, 영어 기본값, 조각 요약 호출에 붙음)
    pub memory_profile_check: PromptSlot,
    /// 대화별 프로필 고쳐 쓰기 지시 (5-P-12, 영어 기본값, {{profile_output}} = 출력 형식)
    pub memory_profile_update: PromptSlot,
    /// 대화별 프로필 블록 머리말 (5-P-12, 영어 기본값)
    pub memory_profile_header: PromptSlot,
    /// 챕터 자동 나누기 지시 (M53, 영어 기본값, {{chapter_output}} = 출력 형식)
    pub memory_chapters: PromptSlot,
    /// 관계도 스냅샷 지시 (M60, 영어 기본값, {{relations_prev}} = 직전 관계도, {{relations_output}} = 출력 형식)
    pub memory_relations: PromptSlot,
    /// 관계가 바뀌었는지만 묻는 지시 (M91, 영어 기본값, {{relations_prev}})
    pub memory_relations_check: PromptSlot,
    /// AI 메모 남기기 지시 (M49, 영어 기본값, {{char}}·{{user}} = 이름)
    pub memory_notes_rule: PromptSlot,
    /// AI 메모 블록 틀 (M49, 영어 기본값, {{notes}} = 메모 줄)
    pub memory_notes_block: PromptSlot,
    /// 이어진 곳의 단기기억 블록 (M74): 대화방 폰은 호스트 대화방의, SNS는 계정마다 그 사람과의 메신저 대화의 단기기억 ({{source}}·{{notes}}, 영어 기본값)
    pub memory_notes_linked: PromptSlot,
    /// 게임 AI 아이템 지급 규칙 (영어 기본값)
    pub give_item_rule: PromptSlot,
    /// 게임 각본가(StoryPlan) 규칙 (한 줄에 하나, 영어 기본값)
    pub story_plan_rules: PromptSlot,
    /// 게임 NPC 대화 StoryPlan 참고 규칙 (영어 기본값)
    pub npc_guide_rule: PromptSlot,
}

/// 사용자가 만든 프롬프트 하나
#[derive(Debug, Serialize, Deserialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptVariant {
    pub id: String,
    pub name: String,
    pub text: String,
}

/// 프롬프트 자리: 만든 것들과 고른 것 (selected가 비었거나 없는 id면 기본값)
#[derive(Debug, Serialize, Clone, Default, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptSlot {
    pub selected: String,
    pub items: Vec<PromptVariant>,
}

impl PromptSlot {
    /// 이전 설정의 빈 문자열도 '지시 없음'이라는 사용자 선택이다.
    pub fn import_phone_mode(&mut self, text: &str) -> bool {
        if text == DEFAULT_PHONE_MODE_PROMPT || !self.items.is_empty() {
            return false;
        }
        self.selected = "mine".into();
        self.items.push(PromptVariant {
            id: self.selected.clone(),
            name: "내 프롬프트".into(),
            text: text.into(),
        });
        true
    }

    /// 고른 프롬프트의 글 (기본값을 쓰면 None)
    pub fn chosen(&self) -> Option<&str> {
        if self.selected.is_empty() {
            return None;
        }
        self.items
            .iter()
            .find(|v| v.id == self.selected)
            .map(|v| v.text.as_str())
            .filter(|t| !t.trim().is_empty())
    }
}

/// 예전(한 줄 글) 저장값도 읽는다: 글이 있으면 "내 프롬프트" 하나를 만들어 고른 상태로
impl<'de> Deserialize<'de> for PromptSlot {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Slot {
                #[serde(default)]
                selected: String,
                #[serde(default)]
                items: Vec<PromptVariant>,
            },
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Text(t) if t.trim().is_empty() => PromptSlot::default(),
            Raw::Text(t) => PromptSlot {
                selected: "mine".into(),
                items: vec![PromptVariant {
                    id: "mine".into(),
                    name: "내 프롬프트".into(),
                    text: t,
                }],
            },
            Raw::Slot { selected, items } => PromptSlot { selected, items },
        })
    }
}

/// 폰 대화의 기본 API·프리셋 (대화에 따로 고르지 않았을 때. 비우면 앱 기본값)
#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PhoneSetting {
    pub api_profile_id: Option<String>,
    /// 폰 대화의 기본 모델 (비우면 그 API의 기본 모델. ADR-020). API를 정했을 때만 쓴다
    pub model: String,
    pub preset_id: Option<String>,
    /// 폰 날짜·시간 직접 설정 여부 (false면 시스템 현재 시각 사용)
    pub custom_datetime_enabled: bool,
    /// 직접 설정한 폰 날짜 (YYYY-MM-DD)
    pub custom_date: String,
    /// 직접 설정한 폰 시간 (HH:MM)
    pub custom_time: String,
    /// 폰 ↔ 대화 연결: 상대 쪽 최근 메시지 몇 개를 건넬지 (ADR-034 ⓓ, 0이면 건네지 않음)
    pub link_recent: u32,
    /// 폰 ↔ 대화 연결: 그 메시지들이 쓸 수 있는 프리셋 컨텍스트의 몫(%) — 넘치면 오래된 것부터 뺌
    pub link_budget_percent: u32,
    /// 선톡은 기본 켜짐. 개별 상대의 "먼저 연락"은 별도로 켜야 한다.
    pub proactive: bool,
    /// 앱·창을 닫아도 선톡 받기 (Android 5-A-6, 데스크톱 트레이 5-A-9). 기본 꺼짐
    pub proactive_background: bool,
    /// SNS ↔ 메신저 기억 나누기 (M48-12): 메신저 답장에 상대의 최근 SNS 활동, SNS 새로고침에 계정별 최근 메신저 대화. 기본 꺼짐 (보내는 글이 늘어남)
    pub sns_link: bool,
    /// AI가 채팅방에 초대 (`<invite>이름</invite>`): 캐릭터·폰 주인(나간 방)을 부를 수 있음. 기본 꺼짐
    pub ai_invite: bool,
    /// 메신저 설정: 새 대화방의 기본 배경화면·이모티콘 (폰 주인마다, 키는 "persona:<id>" / "character:<id>")
    pub room_defaults: HashMap<String, PhoneRoomDefaults>,
}

/// 새 폰 대화방에 처음 넣을 값. 이미 있는 대화방은 바뀌지 않는다
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct PhoneRoomDefaults {
    /// 배경화면 (대화방 meta.phoneWallpaper와 같은 값. 비우면 없음)
    pub wallpaper: Option<String>,
    /// 쓸 이모티콘 팩 이름 (대화방 meta.phoneStickerPacks. None이면 모든 팩)
    pub sticker_packs: Option<Vec<String>>,
}

impl Default for PhoneSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: String::new(),
            preset_id: None,
            custom_datetime_enabled: false,
            custom_date: String::new(),
            custom_time: String::new(),
            link_recent: 10,
            link_budget_percent: 10,
            proactive: true,
            proactive_background: false,
            sns_link: false,
            ai_invite: false,
            room_defaults: HashMap::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TranslateSetting {
    /// 번역에 쓸 API 프로필 (비우면 앱에서 고른 API)
    pub api_profile_id: Option<String>,
    /// 번역에 쓸 모델 (비우면 그 API의 기본 모델. ADR-020)
    pub model: String,
    /// AI 답변을 이 언어로 (예: "한국어")
    pub target_lang: String,
    /// 내 입력을 이 언어로 (예: "English")
    pub input_lang: String,
    /// 새 AI 답변을 자동으로 번역
    pub auto_translate: bool,
}

impl Default for TranslateSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: String::new(),
            target_lang: String::new(),
            input_lang: "English".into(),
            auto_translate: false,
        }
    }
}

impl TranslateSetting {
    /// 사용자가 `target_lang`을 비워 두었으면 기기 화면 언어(`AppSetting.language`)를 따라간다 (ADR-032 ⑤)
    pub fn effective_target_lang(&self, app_lang: &str) -> String {
        let t = self.target_lang.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        if app_lang.trim().starts_with("ko") {
            "한국어".into()
        } else {
            "English".into()
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct TtsSetting {
    /// 음성 API 프로필 (주소 + 키). 종류가 ElevenLabs면 ElevenLabs, 아니면 OpenAI 호환 /audio/speech
    pub api_profile_id: Option<String>,
    /// OpenAI: tts-1 등 / ElevenLabs: model_id (eleven_multilingual_v2 등)
    pub model: String,
    /// OpenAI: 목소리 이름 (alloy 등) / ElevenLabs: voice_id
    pub voice: String,
    /// 0.25 ~ 4.0
    pub speed: f32,
    /// 새 AI 답변을 자동으로 읽기
    pub auto_read: bool,
    /// 따옴표 대사("…"·“…”)만 읽기 — 화면의 `<q>` 강조와 같은 규칙
    pub dialogue_only: bool,
}

impl Default for TtsSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: "eleven_multilingual_v2".into(),
            voice: String::new(),
            speed: 1.0,
            auto_read: false,
            dialogue_only: false,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageGenSetting {
    /// 이미지 API 프로필 (주소 + 키). 종류가 NovelAI면 NovelAI, 아니면 OpenAI 호환 /images/generations
    pub api_profile_id: Option<String>,
    pub model: String,
    /// 예: "1024x1024", NovelAI는 "832x1216"
    pub size: String,
    /// 모든 그림에 붙일 화풍·품질 태그 (예: "anime style, soft lighting" / NovelAI: "masterpiece, best quality")
    pub style_prompt: String,
    /// 메시지를 바로 쓰지 않고 채팅 AI가 먼저 이미지 프롬프트를 쓴다
    pub ai_prompt: bool,
    /// 이미지 프롬프트를 쓸 채팅 API (비우면 대화/앱의 것)
    pub prompt_api_profile_id: Option<String>,
    /// 이미지 프롬프트를 쓸 채팅 모델 (비우면 그 API의 기본 모델. ADR-020)
    pub prompt_model: String,
    /// NovelAI 생성 프리셋 (OpenAI는 쓰지 않음)
    pub negative_prompt: String,
    pub steps: u32,
    pub scale: f32,
    pub sampler: String,
    /// NovelAI 품질 태그: "standard" / "light" / "none" (프롬프트 끝에 붙임)
    #[serde(default = "default_quality")]
    pub quality: String,
    /// 글쓰기 AI가 응답 끝 `<image>` 프롬프트를 쓰고 응답 뒤 자동으로 그림 (응답마다 이미지 요금, 기기 전용, 기본 꺼짐)
    #[serde(default)]
    pub auto_generate: bool,
}

fn default_quality() -> String {
    "standard".into()
}

impl Default for ImageGenSetting {
    fn default() -> Self {
        Self {
            api_profile_id: None,
            model: "nai-diffusion-4-5-full".into(),
            size: "832x1216".into(),
            style_prompt: String::new(),
            ai_prompt: true,
            prompt_api_profile_id: None,
            prompt_model: String::new(),
            negative_prompt: "lowres, bad anatomy, bad hands, text, error, missing fingers, worst quality, low quality, jpeg artifacts, watermark, blurry"
                .into(),
            steps: 28,
            scale: 5.0,
            sampler: "k_euler_ancestral".into(),
            quality: default_quality(),
            auto_generate: false,
        }
    }
}

// 각 설정 타입이 자기 "키"와 "이벤트 이름"만 정의하면 됨
pub trait SettingsDomain: Serialize + DeserializeOwned + Default + Clone + Send + Sync + 'static {
    const STORE_KEY: &'static str;
    const EVENT_NAME: &'static str;
}

impl SettingsDomain for AppSetting {
    const STORE_KEY: &'static str = "app-setting";
    const EVENT_NAME: &'static str = "app_setting::changed";
}

impl SettingsDomain for ThemeSetting {
    const STORE_KEY: &'static str = "theme-setting";
    const EVENT_NAME: &'static str = "theme_setting::changed";
}
impl SettingsDomain for FeatureSetting {
    const STORE_KEY: &'static str = "feature-setting";
    const EVENT_NAME: &'static str = "feature_setting::changed";
}
impl SettingsDomain for PluginSetting {
    const STORE_KEY: &'static str = "plugin-setting";
    const EVENT_NAME: &'static str = "plugin_setting::changed";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proactive_requires_contact_opt_in_and_respects_saved_off() {
        let defaults: PhoneSetting = serde_json::from_str("{}").unwrap();
        assert!(defaults.proactive);
        assert!(!defaults.proactive_background);
        assert!(!serde_json::from_str::<PhoneSetting>(r#"{"proactive":false}"#).unwrap().proactive);
    }

    #[test]
    fn phone_mode_import_preserves_empty_and_custom_text_once() {
        for text in ["", "custom"] {
            let mut slot = PromptSlot::default();
            assert!(!slot.import_phone_mode(DEFAULT_PHONE_MODE_PROMPT));
            assert!(slot.import_phone_mode(text));
            assert!(!slot.import_phone_mode("second"));
            assert_eq!(slot.items[0].text, text);
            assert_eq!(slot.selected, slot.items[0].id);
        }
    }

    #[test]
    fn upgrade_only_the_original_phone_prompt() {
        for (saved, expected) in [(OLD_PHONE_MODE_PROMPT, DEFAULT_PHONE_MODE_PROMPT), ("", ""), ("custom", "custom")] {
            let mut json = serde_json::to_value(AppSetting::default()).unwrap();
            json["phoneModePrompt"] = saved.into();
            let setting: AppSetting = serde_json::from_value(json).unwrap();
            assert_eq!(setting.phone_mode_prompt, expected);
        }
    }

    #[test]
    fn old_app_setting_without_phone_prompt_keeps_other_fields() {
        // phone_mode_prompt가 생기기 전에 저장된 설정
        let old = serde_json::json!({
            "autoUpdate": false,
            "language": "en",
            "selectedPreset": "p1",
            "sendOnEnter": true,
            "showTimestamps": false,
            "selectedApiProfile": "api-1",
            "selectedCharacterId": null,
            "selectedPersonaId": "me",
            "lastPlayedGameId": null
        });
        let s: AppSetting = serde_json::from_value(old).expect("기존 설정이 그대로 읽혀야 함");
        assert_eq!(s.language, "en");
        assert_eq!(s.selected_api_profile.as_deref(), Some("api-1"));
        assert_eq!(s.phone_mode_prompt, DEFAULT_PHONE_MODE_PROMPT);
        // 타이핑 표시가 없던 설정 → 예전 모양 (5-E-17-1)
        assert_eq!(s.typing.style, TypingStyle::Blink);
        assert_eq!(s.typing.text, "");
        // 카드 프레임이 없던 설정 → 빈 목록
        assert!(s.card_frames.is_empty());
    }

    #[test]
    fn card_frames_read_partial_values() {
        let s: AppSetting = serde_json::from_value(serde_json::json!({
            "language": "ko", "selectedPreset": "p", "sendOnEnter": true, "selectedApiProfile": null,
            "selectedCharacterId": null, "selectedPersonaId": "me", "lastPlayedGameId": null,
            "cardFrames": [{ "id": "f1", "name": "틀", "css": ".card{color:red}" }]
        }))
        .unwrap();
        assert_eq!(s.card_frames.len(), 1);
        assert_eq!(s.card_frames[0].html, "{{text}}");
        assert_eq!(s.card_frames[0].css, ".card{color:red}");
    }

    #[test]
    fn typing_indicator_reads_partial_values() {
        let t: TypingIndicator = serde_json::from_value(serde_json::json!({ "style": "bounce" })).unwrap();
        assert_eq!(t.style, TypingStyle::Bounce);
        assert_eq!(t.text, "");
        let t: TypingIndicator = serde_json::from_value(serde_json::json!({ "style": "none", "text": "{{char}} 입력 중…" })).unwrap();
        assert_eq!(t.style, TypingStyle::None);
        assert_eq!(serde_json::to_value(t).unwrap()["style"], "none");
    }

    #[test]
    fn theme_chat_setting_defaults_and_roundtrips_in_theme_and_css_theme() {
        let old_theme: ThemeSetting = serde_json::from_value(serde_json::json!({
            "mode": "dark",
            "selectTheme": "default",
            "isFrameless": true,
            "accentColor": "#8b85f9",
            "fontSize": 16
        }))
        .unwrap();
        assert_eq!(old_theme.chat, ThemeChatSetting::default());

        let css: CssTheme = serde_json::from_value(serde_json::json!({
            "name": "커스텀",
            "author": "me",
            "version": "1.0.0",
            "chat": { "showTimestamps": false, "showAvatars": false, "showMultiCharAvatars": true }
        }))
        .unwrap();
        assert_eq!(
            css.chat,
            Some(ThemeChatSetting {
                show_timestamps: false,
                show_avatars: false,
                show_multi_char_avatars: true,
                ..ThemeChatSetting::default()
            })
        );
    }
}

#[cfg(test)]
mod feature_tests {
    use super::FeatureSetting;

    fn fs(pairs: &[(&str, bool)]) -> FeatureSetting {
        FeatureSetting {
            feature: pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        }
    }

    #[test]
    fn widget_window_follows_widget_and_sub_features() {
        assert!(!fs(&[]).widget_window_wanted());
        assert!(fs(&[("widget", true)]).widget_window_wanted(), "처음 켜면 기본값 등록을 위해 연다");
        assert!(!fs(&[("widget", true), ("widget.music", false), ("widget.mascot", false)]).widget_window_wanted());
        assert!(fs(&[("widget", true), ("widget.music", true), ("widget.mascot", false)]).widget_window_wanted());
        assert!(!fs(&[("widget", false), ("widget.music", true)]).widget_window_wanted());
    }
}

#[cfg(test)]
mod particle_tests {
    use super::*;

    fn with_particles(v: serde_json::Value) -> AppSetting {
        let mut base = serde_json::to_value(AppSetting::default()).unwrap();
        base.as_object_mut().unwrap().insert("particles".into(), v);
        serde_json::from_value(base).unwrap()
    }

    #[test]
    fn particles_default_off_and_read_partial_values() {
        let s = AppSetting::default();
        assert_eq!(s.particles.default.kind, ParticleKind::Off);
        assert!(s.particles.by_character.is_empty());

        let s = with_particles(serde_json::json!({
            "default": { "kind": "snow" },
            "byCharacter": { "c1": { "kind": "meteors", "intensity": "heavy" } }
        }));
        assert_eq!(s.particles.default.kind, ParticleKind::Snow);
        assert_eq!(s.particles.default.intensity, ParticleIntensity::Normal);
        assert_eq!(s.particles.by_character["c1"].intensity, ParticleIntensity::Heavy);
    }
}
