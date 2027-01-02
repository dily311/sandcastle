use serde::{Deserialize, Serialize};

use crate::protocol::{LinkRole, PeerKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandPolicy {
    HostOnly,
    Manage,
    Chat,
    LocalOnClient,
}

/// Effective remote role after applying peer-kind caps.
/// Browser peers are always capped at `LinkRole::Chat`.
pub fn effective_role(role: LinkRole, peer_kind: PeerKind) -> LinkRole {
    match peer_kind {
        PeerKind::Browser => match role {
            LinkRole::Chat | LinkRole::Manage => LinkRole::Chat,
            LinkRole::TransferOnly => LinkRole::TransferOnly,
        },
        PeerKind::App => role,
    }
}

/// Authorizes an RPC command given its classified policy, peer role, and peer kind.
///
/// Security invariants:
/// - `HostOnly` is never allowed remotely.
/// - `LocalOnClient` is never executed on the host remotely.
/// - `TransferOnly` peers have no RPC access.
/// - `Browser` peers are strictly capped at `Chat` (cannot invoke `Manage`).
pub fn check_command_access_with_policy(
    role: LinkRole,
    peer_kind: PeerKind,
    policy: CommandPolicy,
) -> bool {
    let eff = effective_role(role, peer_kind);
    match policy {
        CommandPolicy::HostOnly | CommandPolicy::LocalOnClient => false,
        CommandPolicy::Manage => peer_kind == PeerKind::App && eff == LinkRole::Manage,
        CommandPolicy::Chat => matches!(eff, LinkRole::Chat | LinkRole::Manage),
    }
}

/// Authorizes direct transfer (`/link/v1/transfer/*`, `/link/v1/sync/*`) access.
/// Strictly limited to App peers with `TransferOnly` or `Manage` roles.
pub fn check_transfer_access(role: LinkRole, peer_kind: PeerKind) -> bool {
    peer_kind == PeerKind::App && matches!(role, LinkRole::TransferOnly | LinkRole::Manage)
}

macro_rules! command_policy {
    ($($cmd:ident: $policy:ident $mode:ident($($arg:ident),*) $fence:ident,)*) => {
        pub const COMMANDS: &[&str] = &[$(stringify!($cmd)),*];

        pub fn classify_command(cmd: &str) -> Option<CommandPolicy> {
            match cmd {
                $(stringify!($cmd) => Some(CommandPolicy::$policy),)*
                _ => None,
            }
        }
    };
}
crate::link_commands!(command_policy);

/// Deny-by-default check for remote command execution.
pub fn check_command_access(role: LinkRole, peer_kind: PeerKind, cmd: &str) -> bool {
    let Some(policy) = classify_command(cmd) else {
        return false;
    };
    check_command_access_with_policy(role, peer_kind, policy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deny_by_default_unknown_commands() {
        assert!(!check_command_access(
            LinkRole::Manage,
            PeerKind::App,
            "unknown_future_command_v1"
        ));
        assert!(!check_command_access(
            LinkRole::Chat,
            PeerKind::Browser,
            "unclassified_v1"
        ));
    }

    #[test]
    fn host_only_and_local_on_client_never_allowed_remotely() {
        for role in [LinkRole::Chat, LinkRole::Manage, LinkRole::TransferOnly] {
            for kind in [PeerKind::App, PeerKind::Browser] {
                assert!(!check_command_access(role, kind, "provider_set_secret_v1"));
                assert!(!check_command_access(role, kind, "provider_add_api_key_v1"));
                assert!(!check_command_access(
                    role,
                    kind,
                    "provider_rename_api_key_v1"
                ));
                assert!(!check_command_access(
                    role,
                    kind,
                    "provider_delete_api_key_v1"
                ));
                assert!(!check_command_access(
                    role,
                    kind,
                    "provider_select_api_key_v1"
                ));
                assert!(!check_command_access(role, kind, "data_reset_all_v1"));
                assert!(!check_command_access(role, kind, "device_link_start_v1"));
                assert!(!check_command_access(role, kind, "html_view_v1"));
                assert!(!check_command_access(role, kind, "diag_heartbeat_v1"));
            }
        }
    }

    #[test]
    fn browser_is_strictly_capped_at_chat() {
        assert!(check_command_access(
            LinkRole::Chat,
            PeerKind::Browser,
            "blob_get_v1"
        ));
        assert!(check_command_access(
            LinkRole::Manage,
            PeerKind::Browser,
            "blob_get_v1"
        ));
        assert!(!check_command_access(
            LinkRole::Manage,
            PeerKind::Browser,
            "trash_purge_v1"
        ));
        assert!(!check_command_access(
            LinkRole::Manage,
            PeerKind::Browser,
            "tavern_import_archive_v1"
        ));
        assert!(!check_transfer_access(LinkRole::Manage, PeerKind::Browser));
        assert!(!check_transfer_access(
            LinkRole::TransferOnly,
            PeerKind::Browser
        ));
    }

    #[test]
    fn app_roles_follow_manage_chat_and_transfer_only() {
        assert!(check_command_access(
            LinkRole::Manage,
            PeerKind::App,
            "trash_purge_v1"
        ));
        assert!(check_command_access(
            LinkRole::Manage,
            PeerKind::App,
            "blob_get_v1"
        ));
        assert!(!check_command_access(
            LinkRole::Chat,
            PeerKind::App,
            "trash_purge_v1"
        ));
        assert!(!check_command_access(
            LinkRole::TransferOnly,
            PeerKind::App,
            "blob_get_v1"
        ));
        assert!(check_transfer_access(LinkRole::TransferOnly, PeerKind::App));
        assert!(check_transfer_access(LinkRole::Manage, PeerKind::App));
        assert!(!check_transfer_access(LinkRole::Chat, PeerKind::App));
    }
}
