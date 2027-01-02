use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(tag = "source", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ShimejiAssetRefV1 {
    BlobRef { sha256: String },
    ManagedFile { sha256: String, ext: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiFrameV1 {
    pub asset: ShimejiAssetRefV1,
    pub duration_ms: Option<u32>,
}

/// A single GIF/WebP plays its own frames. Sequences consist solely of PNGs.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiSlotV1 {
    pub frames: Vec<ShimejiFrameV1>,
    pub fps: u8,
    pub loop_mode: bool,
    pub foot_anchor_x: f64,
    pub foot_anchor_y: f64,
}
impl Default for ShimejiSlotV1 {
    fn default() -> Self {
        Self {
            frames: vec![],
            fps: 12,
            loop_mode: true,
            foot_anchor_x: 0.5,
            foot_anchor_y: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiCustomActionV1 {
    pub name: String,
    pub weight: u8,
    pub duration_ms: u32,
    pub slot: ShimejiSlotV1,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiSpritesV1 {
    #[serde(default)]
    pub fall: ShimejiSlotV1,
    #[serde(default)]
    pub walk_left: ShimejiSlotV1,
    #[serde(default)]
    pub custom_actions: Vec<ShimejiCustomActionV1>,
    pub still: Option<ShimejiAssetRefV1>,
    pub walk: ShimejiSlotV1,
    pub sit: ShimejiSlotV1,
    pub sleep: ShimejiSlotV1,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiPlacementV1 {
    pub monitor_key: String,
    pub rel_x: f64,
    pub rel_y: f64,
}
impl Default for ShimejiPlacementV1 {
    fn default() -> Self {
        Self {
            monitor_key: String::new(),
            rel_x: 1.0,
            rel_y: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiSettingsV1 {
    pub enabled: bool,
    pub character_id: String,
    pub sprites: ShimejiSpritesV1,
    pub placement: ShimejiPlacementV1,
    pub scale: f64,
    pub always_on_top: bool,
    pub click_through: bool,
    pub reduced_motion: bool,
}

impl Default for ShimejiSettingsV1 {
    fn default() -> Self {
        Self {
            enabled: false,
            character_id: String::new(),
            sprites: Default::default(),
            placement: Default::default(),
            scale: 1.0,
            always_on_top: true,
            click_through: false,
            reduced_motion: false,
        }
    }
}

/// Fixed native slots bound the number of WebView windows and aggregate decoded artwork.
pub(crate) const SHIMEJI_WINDOWS: [&str; 4] = ["shimeji-widget-0", "shimeji-widget-1", "shimeji-widget-2", "shimeji-widget-3"];

pub(crate) fn shimeji_slot(label: &str) -> Option<u8> {
    SHIMEJI_WINDOWS.iter().position(|name| *name == label).map(|slot| slot as u8)
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiFriendV1 {
    pub slot: u8,
    pub settings: ShimejiSettingsV1,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiImportAssetInputV1 {
    pub ext: String,
    pub data_b64: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiAssetInfoV1 {
    pub asset: ShimejiAssetRefV1,
    pub decoded_bytes: u32,
    pub frames: u32,
    pub mime_type: String,
    pub data_b64: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShimejiMotionV1 {
    #[default]
    Grounded,
    Falling,
    Dragging,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShimejiIntentV1 {
    Left,
    Right,
    Rest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiPhysicsViewV1 {
    pub motion: ShimejiMotionV1,
    pub perched: bool,
    pub layout_seq: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiWidgetViewV1 {
    #[serde(default)]
    pub physics: ShimejiPhysicsViewV1,
    pub layout: ShimejiWidgetLayoutV1,
    pub menu_side: Option<ShimejiMenuSideV1>,
    pub sprites: ShimejiSpritesV1,
    pub scale: f64,
    pub reduced_motion: bool,
    pub has_envelope: bool,
    pub hidden: bool,
    pub language: String,
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShimejiMenuSideV1 {
    Left,
    Right,
    Top,
    Bottom,
    Overlay,
}
/// Physical monitor-local rectangle. The widget uses percentages of its own host,
/// so mixed-DPI monitors do not need a second CSS-coordinate conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiWidgetRectV1 {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiWidgetLayoutV1 {
    pub width: u32,
    pub height: u32,
    pub sprite: ShimejiWidgetRectV1,
    pub menu: Option<ShimejiWidgetRectV1>,
    pub menu_side: Option<ShimejiMenuSideV1>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShimejiWidgetActionResultV1 {
    #[serde(default)]
    pub physics: ShimejiPhysicsViewV1,
    pub handled: bool,
    pub turned: bool,
    pub layout: Option<ShimejiWidgetLayoutV1>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ShimejiWidgetActionV1 {
    OpenMenu,
    CloseMenu,
    Step { delta: f64 },
    Tick { intent: ShimejiIntentV1 },
    CancelDrag,
    DragStart,
    DragMove,
    Drop,
    SetScale { scale: f64 },
    SetClickThrough,
    HideTemporarily,
    Disable,
    ClickEnvelope,
    ToggleMusicWidget,
}
