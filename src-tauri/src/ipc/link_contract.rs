use link_core::protocol::LinkRole;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Serialize, Deserialize, Type, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkRoleV1 {
    Chat,
    Manage,
    TransferOnly,
}

impl From<LinkRoleV1> for LinkRole {
    fn from(value: LinkRoleV1) -> Self {
        match value {
            LinkRoleV1::Chat => Self::Chat,
            LinkRoleV1::Manage => Self::Manage,
            LinkRoleV1::TransferOnly => Self::TransferOnly,
        }
    }
}

impl From<LinkRole> for LinkRoleV1 {
    fn from(value: LinkRole) -> Self {
        match value {
            LinkRole::Chat => Self::Chat,
            LinkRole::Manage => Self::Manage,
            LinkRole::TransferOnly => Self::TransferOnly,
        }
    }
}

#[derive(Serialize, Deserialize, Type, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkPeerKindV1 {
    App,
    Browser,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkStartHostV1 {
    pub host_name: String,
    pub bind_addrs: Vec<String>,
    pub fixed_port: u16,
    pub fixed_view_port: u16,
    pub default_role: LinkRoleV1,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatusV1 {
    pub running: bool,
    pub host_name: String,
    pub interfaces: Vec<String>,
    pub last_bind_addrs: Vec<String>,
    pub fixed_port: u16,
    pub fixed_view_port: u16,
    pub default_role: LinkRoleV1,
    pub spki_sha256: Option<String>,
    pub peers: Vec<LinkPeerV1>,
    pub pending_browser: Option<LinkBrowserApprovalV1>,
    pub hosts: Vec<LinkRemoteHostV1>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkPeerV1 {
    pub peer_id: String,
    pub name: String,
    pub kind: LinkPeerKindV1,
    pub role: LinkRoleV1,
    pub created_at_ms: String,
    pub last_seen_at_ms: String,
    pub user_agent: Option<String>,
    pub remote_ip: Option<String>,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkBrowserApprovalV1 {
    pub request_id: String,
    pub client_name: String,
    pub user_agent: String,
    pub remote_ip: String,
    pub expires_at_ms: String,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkRemoteHostV1 {
    pub host_id: String,
    pub host_name: String,
    pub addresses: Vec<String>,
    pub port: u16,
    pub spki_sha256_hex: String,
    pub role: LinkRoleV1,
    pub paired_at_ms: String,
    pub last_connected_ms: String,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkPairingV1 {
    pub pairing_id: String,
    pub qr_uri: String,
    pub browser_urls: Vec<String>,
    pub browser_code: String,
    pub manual_spake2_code: String,
    pub expires_at_ms: String,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkUpdateHostAddressesV1 {
    pub host_id: String,
    pub addresses: Vec<String>,
    #[serde(default)]
    pub port: Option<u16>,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkManualPairV1 {
    pub address: String,
    pub port: u16,
    pub pairing_id: String,
    pub code: String,
    pub client_name: String,
}

#[derive(Serialize, Deserialize, Type, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkPingV1 {
    pub host_name: String,
    pub spki_sha256: String,
    pub peer_id: String,
    pub role: LinkRoleV1,
    pub peer_kind: LinkPeerKindV1,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkDownloadV1 {
    pub host_id: String,
    pub mode: super::BackupRestoreModeV1,
    #[serde(default)]
    pub confirm_replace: bool,
    #[serde(default)]
    pub transfer_settings: bool,
    #[serde(default)]
    pub transfer_secrets: bool,
}

#[derive(Serialize, Type, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LinkSecretProfileV1 {
    pub profile_id: String,
    pub name: String,
    pub bound_target: String,
}

#[derive(Serialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkSecretStageV1 {
    AwaitingHostSecretsApproval,
    AwaitingHostGrantApproval,
    Granted,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkPendingSecretsV1 {
    pub grant_id: String,
    pub stage: LinkSecretStageV1,
    pub profiles: Vec<LinkSecretProfileV1>,
    pub expires_at_ms: String,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LinkTransferV1 {
    pub session_id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub local_host: bool,
    pub direction: LinkTransferDirectionV1,
    pub stage: LinkTransferStageV1,
    pub committed_offset: String,
    pub byte_len: String,
    pub archive_sha256: String,
    pub host_db_bytes: String,
    pub stories: u32,
    pub people: u32,
    pub events: u32,
    pub libraries: u32,
    pub blobs: u32,
    pub pending_secrets: Option<LinkPendingSecretsV1>,
    pub error: Option<String>,
    /// The archive is already in this device's data, whatever happens after.
    pub restored: bool,
}

#[derive(Serialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkTransferDirectionV1 {
    DownloadToClient,
    UploadToHost,
}

impl From<link_core::protocol::TransferDirection> for LinkTransferDirectionV1 {
    fn from(value: link_core::protocol::TransferDirection) -> Self {
        use link_core::protocol::TransferDirection;
        match value {
            TransferDirection::DownloadToClient => Self::DownloadToClient,
            TransferDirection::UploadToHost => Self::UploadToHost,
        }
    }
}

#[derive(Serialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkTransferStageV1 {
    Preparing,
    Receiving,
    Verified,
    AwaitingHostApproval,
    Approved,
    Restoring,
    Finalizing,
    Committed,
    Failed,
    Cancelled,
}

impl From<link_core::protocol::TransferStage> for LinkTransferStageV1 {
    fn from(value: link_core::protocol::TransferStage) -> Self {
        use link_core::protocol::TransferStage;
        match value {
            TransferStage::Preparing => Self::Preparing,
            TransferStage::Receiving => Self::Receiving,
            TransferStage::Verified => Self::Verified,
            TransferStage::AwaitingHostApproval => Self::AwaitingHostApproval,
            TransferStage::Approved => Self::Approved,
            TransferStage::Restoring => Self::Restoring,
            TransferStage::Finalizing => Self::Finalizing,
            TransferStage::Committed => Self::Committed,
            TransferStage::Failed => Self::Failed,
            TransferStage::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Serialize, Deserialize, Type, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkBootstrapV1 {
    pub story_database_id: String,
    pub host_device_id: String,
    pub host_name: String,
    pub role: LinkRoleV1,
    pub peer_kind: LinkPeerKindV1,
    pub restore_generation: String,
    pub visibility_epoch: String,
    pub view_port: u16,
}

#[derive(Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledReplyInputV1 {
    pub story_id: String,
    pub draft_id: String,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
}

/// The generated command table selects the response type on the calling side.
#[derive(Serialize, Type)]
#[serde(transparent)]
pub struct LinkRpcValueV1(#[specta(type = specta_typescript::Unknown)] pub serde_json::Value);

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkDiscoveredHostV1 {
    pub host_name: String,
    pub addresses: Vec<String>,
    pub port: u16,
    pub spki_prefix: String,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkLanSyncInfoV1 {
    pub mailbox_id: String,
    pub host_spki_sha256: String,
    pub target_key: String,
}

#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkHostMailboxV1 {
    pub mailbox_path: String,
    pub mailbox_id: String,
}

/// Android 17 asks the person before the app may reach devices on the local network.
#[derive(Serialize, Deserialize, Type, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkLocalNetworkPermissionV1 {
    pub granted: bool,
    pub can_ask_again: bool,
}
