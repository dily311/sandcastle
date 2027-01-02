//! Remote entry point. Only the registry can name a handler. Tauri state and the
//! application handle are injected, never accepted from the request body.
use super::{Error, LinkRole, PeerKind};
use crate::{
    ipc::{
        self,
        phase1_commands::{error, invalid},
        IpcErrorV1,
    },
    AppState,
};
use link_core::policy::{check_command_access_with_policy, classify_command, CommandPolicy};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use tauri::Manager;
use tokio::sync::broadcast;

pub(super) type Reply<T = Value> = Result<T, IpcErrorV1>;

pub(super) fn denied() -> IpcErrorV1 {
    error("LINK_FORBIDDEN")
}

pub(super) fn arg<T: DeserializeOwned>(args: &mut Value, key: &str) -> Reply<T> {
    serde_json::from_value(args.get_mut(key).map(Value::take).unwrap_or_default()).map_err(|_| invalid())
}

pub(super) fn encode(value: impl Serialize) -> Reply {
    serde_json::to_value(value).map_err(|_| error("LINK_SERIALIZATION_ERROR"))
}

#[derive(Clone)]
pub(crate) struct ArchiveTarget {
    pub id: String,
    pub progress: broadcast::Sender<ipc::ArchiveProgressV1>,
    /// Takes room in the peer's staging area as an output file grows.
    pub grow: Option<crate::tavern_io::Grow>,
}
tokio::task_local! {
    pub(crate) static ARCHIVE: ArchiveTarget;
    pub(super) static REMOTE_CHAT: bool;
}
pub(crate) fn chat_peer() -> bool {
    REMOTE_CHAT.try_with(|chat| *chat).unwrap_or(false)
}

// Erase the handler future at the match arm. This keeps the HTTP service
// independent of the size and nested futures of every individual handler.
type ResponseFuture<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Reply> + Send + 'a>>;
fn response<'a, T: Serialize>(call: impl std::future::Future<Output = Reply<T>> + Send + 'a) -> ResponseFuture<'a> {
    Box::pin(async move { encode(call.await?) })
}

pub(super) struct Target<'a> {
    pub app: Option<&'a tauri::AppHandle>,
    pub state: Option<tauri::State<'a, AppState>>,
}
macro_rules! parameter {
    ($app:ident,$args:ident,state) => {
        $app.state.ok_or_else(|| error("LINK_HOST_OFF"))?
    };
    ($app:ident,$args:ident,app) => {
        $app.app.ok_or_else(|| error("LINK_HOST_OFF"))?.clone()
    };
    ($app:ident,$args:ident,$key:ident) => {
        arg(&mut $args, stringify!($key))?
    };
}
macro_rules! invoke {
    (call,$cmd:ident,$app:ident,$args:ident,$($arg:ident),*) => {
        response(ipc::$cmd($(parameter!($app,$args,$arg)),*))
    };
    (sync,$cmd:ident,$app:ident,$args:ident,$($arg:ident),*) => {
        Box::pin(std::future::ready(encode(ipc::$cmd($(parameter!($app,$args,$arg)),*)?)))
    };
    (plain,$cmd:ident,$app:ident,$args:ident,$($arg:ident),*) => {
        Box::pin(std::future::ready(encode(ipc::$cmd($(parameter!($app,$args,$arg)),*))))
    };
    (special,$cmd:ident,$app:ident,$args:ident,$($arg:ident),*) => {return Err(denied())};
    (blocked,$cmd:ident,$app:ident,$args:ident,$($arg:ident),*) => {return Err(denied())};
}

enum Fence {
    None,
    Root,
    Input,
}
macro_rules! dispatcher {
    ($($cmd:ident: $policy:ident $mode:ident($($arg:ident),*) $fence:ident,)*) => {
        pub(crate) fn wire_args(cmd:&str)->impl Iterator<Item=&'static str> {
            let names:&[&str]=match cmd {
                $(stringify!($cmd)=>&[$(stringify!($arg)),*],)*
                _=>&[],
            };
            names.iter().copied().filter(|a| !matches!(*a,"app"|"state"))
        }
        fn fence_location(cmd:&str)->Fence {
            match cmd {
                $(stringify!($cmd)=>Fence::$fence,)*
                _=>Fence::None,
            }
        }
        pub(super) async fn dispatch(app:Target<'_>,cmd:&str,mut args:Value)->Reply {
            let call:ResponseFuture<'_>=match cmd {
                $(stringify!($cmd)=>invoke!($mode,$cmd,app,args,$($arg),*),)*
                _=>return Err(denied()),
            };
            call.await
        }
    };
}
link_core::link_commands!(dispatcher);

pub(super) fn authorize(role: LinkRole, kind: PeerKind, cmd: &str, args: &Value) -> Reply<()> {
    let policy = classify_command(cmd).unwrap_or(CommandPolicy::HostOnly);
    let view = kind == PeerKind::Browser && cmd == "html_view_v1" && role != LinkRole::TransferOnly;
    if !view && !check_command_access_with_policy(role, kind, policy) {
        return Err(denied());
    }
    let fields = args.as_object().ok_or_else(invalid)?;
    if fields.keys().any(|k| !wire_args(cmd).any(|arg| arg == k)) {
        return Err(invalid());
    }
    let fence = match fence_location(cmd) {
        Fence::Input => Some(&args["input"]),
        Fence::Root => Some(args),
        Fence::None => None,
    };
    if let Some(seen) = fence {
        for key in ["expectedVisibilityEpoch", "expectedRestoreGeneration"] {
            if !seen[key].as_str().is_some_and(|s| s.parse::<u64>().is_ok()) {
                return Err(error("LINK_FENCE_REQUIRED"));
            }
        }
    }
    if cmd == "app_settings_set_v1" {
        let patch = args["patch"].as_object().ok_or_else(invalid)?;
        if patch
            .keys()
            .any(|key| !matches!(key.as_str(), "chapterRecent" | "storyCards" | "statusPlace" | "noticePlace"))
        {
            return Err(denied());
        }
    }
    if cmd == "library_upsert_v1" && matches!(args["input"]["kind"].as_str(), Some("user_script" | "story_script")) {
        return Err(denied());
    }
    Ok(())
}

fn peer_settings(mut settings: crate::app_settings::AppSettingsV1) -> Reply {
    settings.music.allow_youtube_embed = false;
    encode(settings)
}

#[test]
fn music_policy_blocks_every_remote_command() {
    let commands: Vec<_> = link_core::policy::COMMANDS.iter().filter(|c| c.starts_with("music_")).collect();
    assert_eq!(commands.len(), 36);
    let host_only = [
        "music_widget_set_open_v1",
        "music_widget_exchange_v1",
        "music_widget_poll_v1",
        "music_widget_action_v1",
        "music_reveal_track_v1",
    ];
    assert!(host_only.iter().all(|cmd| commands.contains(&cmd)));
    assert_eq!(
        commands
            .iter()
            .filter(|cmd| classify_command(cmd) == Some(CommandPolicy::LocalOnClient))
            .count(),
        31
    );
    for cmd in commands {
        let expected = if host_only.contains(cmd) {
            CommandPolicy::HostOnly
        } else {
            CommandPolicy::LocalOnClient
        };
        assert_eq!(classify_command(cmd), Some(expected));
        for kind in [PeerKind::App, PeerKind::Browser] {
            assert!(authorize(LinkRole::Manage, kind, cmd, &serde_json::json!({})).is_err());
        }
    }
    assert!(authorize(
        LinkRole::Manage,
        PeerKind::App,
        "app_settings_set_v1",
        &serde_json::json!({"patch":{"music":{"allowYoutubeEmbed":true}}})
    )
    .is_err());
}

#[test]
fn peer_settings_never_disclose_consent() {
    let mut settings = crate::app_settings::AppSettingsV1::default();
    settings.music.allow_youtube_embed = true;
    assert_eq!(peer_settings(settings.clone()).unwrap()["music"]["allowYoutubeEmbed"], false);
    assert!(settings.music.allow_youtube_embed);
}

pub(super) async fn execute(host: &super::SharedHost, peer: &super::PeerSessionData, authority: &str, cmd: &str, mut args: Value) -> Reply {
    let role = peer.role;
    authorize(role, peer.kind, cmd, &args)?;
    if cmd == "notify_set_focus_v1" {
        return Ok(Value::Null);
    }
    if cmd == "html_view_v1" {
        let html = arg(&mut args, "html")?;
        return super::web::register(host, peer, authority, html).map(Value::String);
    }
    let app = super::lock_host(host)?.app.clone();
    if matches!(cmd, "app_settings_get_v1" | "app_settings_set_v1") {
        let state = app.as_ref().ok_or(Error::Local("LINK_HOST_OFF"))?.state::<AppState>();
        return peer_settings(if cmd == "app_settings_get_v1" {
            state.settings.get()
        } else {
            state.settings.update(arg(&mut args, "patch")?).map_err(|_| error("APP_SETTINGS_IO_ERROR"))?
        });
    }
    if matches!(cmd, "file_stage_v1" | "file_read_v1" | "file_out_v1") {
        let files = peer.files.clone();
        let cmd = cmd.to_owned();
        return tokio::task::spawn_blocking(move || files.call(&cmd, args))
            .await
            .map_err(|_| error("FILE_STAGE_ERROR"))?;
    }
    let archive = peer.files.resolve_archive(cmd, &mut args)?;
    let target = Target {
        app: app.as_ref(),
        state: app.as_ref().map(|a| a.state::<AppState>()),
    };
    if matches!(cmd, "task_cancel_v1" | "task_resume_v1" | "task_dismiss_v1") {
        let state = target.state.as_ref().ok_or_else(|| error("LINK_HOST_OFF"))?;
        ipc::remote_task_allowed(state, args["taskId"].as_str().ok_or_else(invalid)?).await?;
    }
    if cmd == "task_snapshot_v1" {
        return REMOTE_CHAT
            .scope(role == LinkRole::Chat, dispatch(target, cmd, args))
            .await
            .map(remote_snapshot);
    }
    let call = REMOTE_CHAT.scope(role == LinkRole::Chat, dispatch(target, cmd, args));
    let Some(id) = archive else {
        return call.await;
    };
    let grow = (cmd == "tavern_export_archive_v1").then(|| {
        let (files, id) = (peer.files.clone(), id.clone());
        std::sync::Arc::new(move |n| files.grow(&id, n)) as crate::tavern_io::Grow
    });
    let result = ARCHIVE
        .scope(
            ArchiveTarget {
                id: id.clone(),
                progress: peer.progress.clone(),
                grow,
            },
            call,
        )
        .await;
    if cmd == "tavern_export_archive_v1" {
        let files = peer.files.clone();
        tokio::task::spawn_blocking(move || files.settle_output(&id))
            .await
            .map_err(|_| error("FILE_STAGE_ERROR"))??;
    }
    result
}

/// Host tasks such as sync never reach a remote peer, not even as a name.
pub(super) fn remote_snapshot(mut snapshot: Value) -> Value {
    let mut kept = std::collections::HashSet::new();
    if let Some(tasks) = snapshot["tasks"].as_array_mut() {
        tasks.retain(|t| {
            let open = ipc::remote_task_visible(t["taskType"].as_str().unwrap_or_default(), t["scopeKey"].as_str().unwrap_or_default());
            if open {
                kept.insert(t["id"].as_str().unwrap_or_default().to_owned());
            }
            open
        });
    }
    if let Some(progress) = snapshot["activeProgress"].as_array_mut() {
        progress.retain(|p| p["taskId"].as_str().is_some_and(|id| kept.contains(id)));
    }
    snapshot
}

/// Host paths have no meaning on another device. In particular sync settings
/// can contain a local folder path even when the caller only asked for status.
/// Only fields named as paths are cleared; story text that looks like a path stays as written.
pub(super) fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if key == "path" || key.ends_with("Path") || key.ends_with("Paths") {
                    *v = Value::Null;
                } else {
                    redact(v)
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        _ => {}
    }
}

#[cfg(test)]
#[test]
fn redaction_clears_path_fields_and_keeps_story_text() {
    let mut value = serde_json::json!({
        "folderPath": "C:\\Users\\me\\Sync",
        "path": "/data/x",
        "sourcePaths": ["C:\\a.png"],
        "events": [{"body": "C:\\Windows 폴더를 열었다", "note": "\\\\server\\share", "destPath": "D:\\out"}],
    });
    redact(&mut value);
    assert_eq!(
        value,
        serde_json::json!({
            "folderPath": null,
            "path": null,
            "sourcePaths": null,
            "events": [{"body": "C:\\Windows 폴더를 열었다", "note": "\\\\server\\share", "destPath": null}],
        })
    );
}
