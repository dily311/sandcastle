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
    pub manual_spake2_code: String,
    pub expires_at_ms: String,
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
