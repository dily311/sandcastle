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

/// Baseline command classification table per `plans/device-link.md` §5.3.
/// Unknown commands return `None` and are denied by default.
/// Phase 3 wires the exhaustive macro-generated table into this same policy model.
pub fn classify_command(cmd: &str) -> Option<CommandPolicy> {
    if cmd.starts_with("device_link_") {
        return Some(CommandPolicy::HostOnly);
    }

    match cmd {
        // HostOnly: keys, budget, sync config, backup/restore, data reset, scripts, OS notify, host diagnostics
        "provider_set_secret_v1"
        | "provider_upsert_profile_v1"
        | "provider_delete_profile_v1"
        | "provider_set_budget_policy_v1"
        | "provider_set_model_price_v1"
        | "sync_configure_v1"
        | "sync_start_v1"
        | "sync_oauth_start_v1"
        | "sync_oauth_complete_v1"
        | "backup_export_v1"
        | "backup_inspect_v1"
        | "backup_restore_v1"
        | "data_reset_all_v1"
        | "user_script_set_approval_v1"
        | "user_script_upsert_v1"
        | "user_script_delete_v1"
        | "user_script_test_run_v1"
        | "user_script_run_manual_v1"
        | "notify_set_settings_v1"
        | "notify_request_permission_v1"
        | "notify_send_test_v1"
        | "task_submit_v1"
        | "diag_tail_v1"
        | "generate_list_cache_diagnostics_v1" => Some(CommandPolicy::HostOnly),

        // Manage: archives, imports, destructive trash purge, sync conflict resolution, proactive schedule
        "tavern_import_archive_v1"
        | "tavern_export_archive_v1"
        | "assets_import_zip_v1"
        | "font_import_v1"
        | "sticker_pack_import_v1"
        | "tavern_import_v1"
        | "tavern_import_chat_jsonl_v1"
        | "sync_resolve_conflict_v1"
        | "trash_purge_v1"
        | "schedule_set_proactive_policy_v1" => Some(CommandPolicy::Manage),

        // Chat: interactive story/chat operations and peer-confined file staging
        "app_settings_set_v1"
        | "story_soft_delete_v1"
        | "notify_set_focus_v1"
        | "file_stage_v1"
        | "file_out_v1"
        | "file_read_v1"
        | "slash_execute_v1"
        | "thread_export_v1"
        | "tavern_export_chat_jsonl_v1"
        | "blob_get_v1"
        | "task_snapshot_v1" => Some(CommandPolicy::Chat),

        // LocalOnClient: never forwarded to host
        "html_view_v1"
        | "diag_heartbeat_v1"
        | "diag_report_frontend_error_v1"
        | "prompt_formats_v1" => Some(CommandPolicy::LocalOnClient),

        // Deny-by-default for any unclassified command
        _ => None,
    }
}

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
