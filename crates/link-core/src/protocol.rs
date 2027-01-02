use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::error::{LinkError, Result};

pub const QR_URI_PREFIX: &str = "sandcastle-link://v1?payload=";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRole {
    Chat,
    Manage,
    TransferOnly,
}

impl LinkRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Manage => "manage",
            Self::TransferOnly => "transfer_only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerKind {
    App,
    Browser,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecord {
    pub peer_id: String,
    pub name: String,
    pub kind: PeerKind,
    pub role: LinkRole,
    /// Lowercase hex-encoded SHA-256 of the raw link token. Never stores the raw token.
    pub token_sha256_hex: String,
    pub created_at_ms: i64,
    pub last_seen_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_ip: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrAppPayload {
    pub host_name: String,
    pub addresses: Vec<String>,
    pub port: u16,
    /// Lowercase hex-encoded 32-byte SPKI SHA-256 digest (64 hex chars).
    pub spki_sha256: String,
    pub pairing_id: String,
    pub app_qr_code: String,
    pub default_role: LinkRole,
}

impl QrAppPayload {
    pub fn to_uri(&self) -> Result<String> {
        let json = serde_json::to_vec(self)
            .map_err(|e| LinkError::InvalidInput(format!("failed to serialize QR payload: {e}")))?;
        Ok(format!("{QR_URI_PREFIX}{}", URL_SAFE_NO_PAD.encode(json)))
    }

    pub fn from_uri(uri: &str) -> Result<Self> {
        let encoded = uri.strip_prefix(QR_URI_PREFIX).ok_or_else(|| {
            LinkError::InvalidInput("invalid sandcastle-link QR URI prefix".into())
        })?;
        let raw = URL_SAFE_NO_PAD.decode(encoded).map_err(|e| {
            LinkError::InvalidInput(format!("invalid base64url in QR payload: {e}"))
        })?;
        serde_json::from_slice(&raw)
            .map_err(|e| LinkError::InvalidInput(format!("invalid QR payload JSON: {e}")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairQrRequest {
    pub pairing_id: String,
    pub app_qr_code: String,
    pub client_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairQrResponse {
    pub peer_id: String,
    pub link_token: String,
    pub role: LinkRole,
    pub host_name: String,
    pub spki_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpakeStartRequest {
    pub pairing_id: String,
    pub client_name: String,
    /// Base64url (no-pad) encoded SPAKE2 client round-1 message.
    pub client_spake_msg: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpakeStartResponse {
    pub attempt_id: String,
    /// Base64url (no-pad) encoded SPAKE2 server round-1 message.
    pub server_spake_msg: String,
    /// Base64url (no-pad) encoded 32-byte HMAC-SHA256 host transcript MAC.
    pub host_mac: String,
    pub role: LinkRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpakeFinishRequest {
    pub pairing_id: String,
    pub attempt_id: String,
    /// Base64url (no-pad) encoded 32-byte HMAC-SHA256 client transcript MAC.
    pub client_mac: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpakeFinishResponse {
    pub peer_id: String,
    pub link_token: String,
    pub role: LinkRole,
    pub host_name: String,
    pub spki_sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPairStatus {
    PendingHostApproval,
    Approved,
    Rejected,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPairRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing_id: Option<String>,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPairResponse {
    pub request_id: String,
    pub status: BrowserPairStatus,
    pub expires_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csrf_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub story_database_id: String,
    pub host_device_id: String,
    pub host_name: String,
    pub role: LinkRole,
    pub peer_kind: PeerKind,
    pub restore_generation: u64,
    pub visibility_epoch: u64,
    pub view_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkErrorBody {
    pub code: String,
    pub message: String,
}

impl From<&LinkError> for LinkErrorBody {
    fn from(err: &LinkError) -> Self {
        Self {
            code: err.error_code().to_owned(),
            message: err.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    DownloadToClient,
    UploadToHost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStage {
    Preparing,
    Receiving,
    Verified,
    AwaitingHostApproval,
    Approved,
    Restoring,
    /// Restored here. Settings and keys asked for with the transfer are still coming.
    Finalizing,
    Committed,
    Failed,
    Cancelled,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferManifestSummary {
    pub stories: u32,
    pub people: u32,
    pub events: u32,
    pub libraries: u32,
    pub blobs: u32,
    pub byte_len: u64,
    pub archive_sha256: String,
    pub host_db_bytes: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferSessionResponse {
    pub session_id: String,
    pub manifest: TransferManifestSummary,
    pub passphrase: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadSessionRequest {
    pub byte_len: u64,
    pub archive_sha256: String,
    pub passphrase: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadSessionResponse {
    pub session_id: String,
    pub committed_offset: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OffsetResponse {
    pub committed_offset: u64,
    pub expected_len: u64,
    pub stage: TransferStage,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretsRequestBody {
    pub session_id: String,
    pub profile_ids: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretsGrantSummary {
    pub grant_id: String,
    pub session_id: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretsClaimBody {
    pub grant_id: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretEntry {
    pub profile_id: String,
    pub bound_target: String,
    pub secret: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretsClaimResponse {
    pub entries: Vec<SecretEntry>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecretsUploadBody {
    pub session_id: String,
    pub entries: Vec<SecretEntry>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppSettingsSubset {
    pub utility_prompts: serde_json::Value,
    pub memory_auto_extract: bool,
    pub memory_extract_every: u32,
    pub memory_model: Option<serde_json::Value>,
    pub chapter_recent: u32,
    pub media: serde_json::Value,
    pub story_cards: bool,
    pub external_media: bool,
    pub delete_permanently: bool,
    pub default_profile_id: Option<String>,
    pub default_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanSyncInfoResponse {
    pub mailbox_id: String,
    pub host_spki_sha256: String,
    pub target_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanSyncEntry {
    pub name: String,
    pub size: u64,
    pub version_tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanSyncListResponse {
    pub entries: Vec<LanSyncEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LanSyncPutResponse {
    pub version_tag: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_app_payload_uri_roundtrip() {
        let payload = QrAppPayload {
            host_name: "Desktop PC".into(),
            addresses: vec!["192.168.1.20".into(), "100.64.1.5".into()],
            port: 37912,
            spki_sha256: "a".repeat(64),
            pairing_id: "pair-1".into(),
            app_qr_code: "secret-qr-code".into(),
            default_role: LinkRole::Manage,
        };
        let uri = payload.to_uri().unwrap();
        assert!(uri.starts_with(QR_URI_PREFIX));
        let parsed = QrAppPayload::from_uri(&uri).unwrap();
        assert_eq!(parsed, payload);
    }
}
