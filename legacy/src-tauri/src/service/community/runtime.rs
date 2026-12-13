//! 커뮤니티 플러그인 런타임 (CLAUDE.md 6-D-2, ADR-012).
//!
//! - **도는 플러그인 목록**(메모리): 화면의 플러그인 호스트가 `start`를 부를 때 켜진 플러그인으로 채운다.
//!   부르기 전에는 비어 있다(Lazy Initialization). 끄기·지우기·업데이트는 곧바로 목록에서 뺀다.
//! - **서빙** (`plugin://localhost/…`, Windows/Android는 `http://plugin.localhost/…`): 목록에 있는 플러그인의
//!   폴더 안 파일만. `/<id>/__host`는 SDK와 main을 부르는 문서, `/__sdk.js`는 SDK.
//!   CSP는 플러그인 자기 경로만 허용하고 네트워크(connect-src)·하위 프레임·form을 막는다.
//! - **호출** (`call_user_plugin`): 메서드마다 필요한 권한(`API`)을 허락받았는지, 초당 호출 수, 오류 수를 본다.
//!   1분에 오류가 많으면 이번 실행 동안 멈춘다(suspended). 기록은 플러그인마다 최근 것만 메모리에.
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::http::{Request, Response, StatusCode};

use super::{manifest::API_VERSION, package, UserPlugin};
use crate::error::{AppError, Result};

/// 메서드 → 필요한 권한 (없으면 누구나). 여기 없는 메서드는 거절한다. 화면도 같은 표로 먼저 거른다.
pub const API: &[(&str, Option<&str>)] = &[
    ("log", None),
    ("report", None),
    ("app.info", None),
    // 지금 화면의 대화·캐릭터 id (화면의 호스트가 답함, 6-D-6)
    ("app.context", None),
    // 사용자가 설정 화면에서 정한 이 플러그인의 설정값 (읽기만, 6-D-8)
    ("settings.get", None),
    // AI 글 생성 (6-D-7) — 작업·예산 한도 안에서, 실행 주체는 호스트가 정한다
    ("ai.generate", Some("ai")),
    ("storage.get", Some("storage")),
    ("storage.set", Some("storage")),
    ("storage.delete", Some("storage")),
    ("storage.keys", Some("storage")),
    // 데이터 읽기 (6-D-3)
    ("data.character.list", Some("data.read:character")),
    ("data.character.get", Some("data.read:character")),
    ("data.persona.list", Some("data.read:persona")),
    ("data.persona.get", Some("data.read:persona")),
    ("data.lorebook.list", Some("data.read:lorebook")),
    ("data.lorebook.get", Some("data.read:lorebook")),
    ("data.chat.list", Some("data.read:chat")),
    ("data.chat.messages", Some("data.read:chat")),
    // 고치기 제안 (6-D-3) — 원본은 사용자가 승인해야 바뀐다
    ("data.character.propose", Some("data.write:character")),
    ("data.persona.propose", Some("data.write:persona")),
    ("data.lorebook.propose", Some("data.write:lorebook")),
    ("data.chat.propose", Some("data.write:chat")),
];

pub fn required_permission(method: &str) -> Option<Option<&'static str>> {
    API.iter().find(|(m, _)| *m == method).map(|(_, p)| *p)
}

/// 초당 호출 상한
const MAX_CALLS_PER_SEC: usize = 500;
/// 이만큼 1분 안에 오류가 나면 멈춤
pub(crate) const MAX_ERRORS_PER_MIN: usize = 60;
const LOG_KEEP: usize = 200;
const MAX_LOG_CHARS: usize = 2000;

#[derive(Debug, Clone)]
struct Active {
    /// 설치 순서 (훅을 부르는 차례)
    seq: usize,
    name: String,
    version: String,
    main: String,
    granted: BTreeSet<String>,
    dir: PathBuf,
    /// 패널 id → 페이지 (6-D-6)
    panels: HashMap<String, String>,
    /// manifest의 설정 칸 (6-D-8)
    settings: Vec<super::manifest::PluginSettingField>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginLogEntry {
    pub at: i64,
    /// info / warn / error
    pub level: String,
    pub message: String,
}

/// 플러그인 런타임 명시적 상태 머신 (단일 뮤텍스로 Running/Suspended 공존 불가 보장):
/// `Stopped` <-> `Running(Active)` -> `Suspended` --(clear_suspension)--> `Stopped`
#[derive(Default)]
enum RuntimeStatus {
    #[default]
    Stopped,
    Running(Active),
    Suspended,
}

#[derive(Default)]
struct PluginSlot {
    status: RuntimeStatus,
    calls: VecDeque<Instant>,
    errors: VecDeque<Instant>,
    log: VecDeque<PluginLogEntry>,
}

impl PluginSlot {
    fn running(&self) -> Option<&Active> {
        match &self.status {
            RuntimeStatus::Running(a) => Some(a),
            _ => None,
        }
    }

    fn is_suspended(&self) -> bool {
        matches!(self.status, RuntimeStatus::Suspended)
    }

    fn push_log(&mut self, level: &str, message: &str) {
        self.log.push_back(PluginLogEntry {
            at: chrono::Utc::now().timestamp_millis(),
            level: level.to_string(),
            message: message.chars().take(MAX_LOG_CHARS).collect(),
        });
        while self.log.len() > LOG_KEEP {
            self.log.pop_front();
        }
    }
}

static SLOTS: LazyLock<Mutex<HashMap<String, PluginSlot>>> = LazyLock::new(Default::default);

fn slots() -> std::sync::MutexGuard<'static, HashMap<String, PluginSlot>> {
    SLOTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// 화면에 주는 도는 플러그인 정보
#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuntimePlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub host_url: String,
    pub granted: Vec<String>,
    /// 메시지 후처리: notes(표시만) / fix(자동 고침) — 6-D-4
    pub process_mode: String,
    /// 누른 명령 밖에서도 AI를 부르게 허락했나 (6-D-7)
    pub ai_auto: bool,
    /// 오른쪽 패널 탭 (6-D-6): id·제목·주소
    pub panels: Vec<RuntimePanel>,
    pub commands: Vec<super::manifest::CommandDecl>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuntimePanel {
    pub id: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStart {
    pub plugins: Vec<RuntimePlugin>,
    /// 메서드 → 필요한 권한 (화면이 IPC 전에 거른다)
    pub api: HashMap<String, Option<String>>,
}

pub fn origin() -> &'static str {
    if cfg!(any(target_os = "windows", target_os = "android")) {
        "http://plugin.localhost"
    } else {
        "plugin://localhost"
    }
}

pub fn host_url(id: &str) -> String {
    format!("{}/{id}/__host", origin())
}

/// 켜진 플러그인으로 목록을 다시 채운다 (멈춘 플러그인은 빼고)
pub fn start(plugins: &[UserPlugin], base: &Path) -> RuntimeStart {
    let mut map = slots();
    // 기존 Running 상태만 Stopped로 내린다 (Suspended·로그는 유지)
    for slot in map.values_mut() {
        if matches!(slot.status, RuntimeStatus::Running(_)) {
            slot.status = RuntimeStatus::Stopped;
        }
    }
    let mut out = vec![];
    // 설치 순서 (후처리·프롬프트 훅을 이 순서로 부른다)
    let mut plugins: Vec<&UserPlugin> = plugins.iter().collect();
    plugins.sort_by(|a, b| (a.installed_at, &a.id).cmp(&(b.installed_at, &b.id)));
    for p in plugins {
        let slot = map.entry(p.id.clone()).or_default();
        let Some(m) = p.manifest.as_ref().filter(|_| p.enabled && !slot.is_suspended()) else {
            continue;
        };
        let granted: BTreeSet<String> = p.granted.iter().cloned().collect();
        // 허락한 것보다 많은 권한을 요구하면(파일을 손으로 바꾼 경우 등) 돌리지 않는다
        if !m.permissions.iter().all(|x| granted.contains(x)) {
            slot.push_log("error", "manifest의 권한이 허락한 것과 달라 시작하지 않음 — 다시 켜서 동의하세요");
            continue;
        }
        slot.status = RuntimeStatus::Running(Active {
            seq: out.len(),
            name: m.name.clone(),
            version: m.version.clone(),
            main: m.main.clone(),
            granted,
            dir: base.join(super::PLUGINS_DIR).join(&p.id).join(&p.active_dir),
            panels: m.panels.iter().map(|x| (x.id.clone(), x.page.clone())).collect(),
            settings: m.settings.clone(),
        });
        out.push(RuntimePlugin {
            id: p.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            host_url: host_url(&p.id),
            granted: m.permissions.clone(),
            process_mode: p.process_mode.clone(),
            ai_auto: p.ai_auto,
            panels: m
                .panels
                .iter()
                .map(|x| RuntimePanel {
                    id: x.id.clone(),
                    title: x.title.clone(),
                    url: format!("{}/{}/__panel/{}", origin(), p.id, x.id),
                })
                .collect(),
            commands: m.commands.clone(),
        });
    }
    RuntimeStart {
        plugins: out,
        api: API.iter().map(|(m, p)| (m.to_string(), p.map(str::to_string))).collect(),
    }
}

/// 모두 내림 (코어 플러그인을 껐을 때)
pub fn stop_all() {
    for slot in slots().values_mut() {
        if matches!(slot.status, RuntimeStatus::Running(_)) {
            slot.status = RuntimeStatus::Stopped;
        }
    }
}

/// 하나 내림 (끄기·지우기·업데이트)
pub fn stop(id: &str) {
    if let Some(slot) = slots().get_mut(id) {
        if matches!(slot.status, RuntimeStatus::Running(_)) {
            slot.status = RuntimeStatus::Stopped;
        }
    }
}

pub fn is_running(id: &str) -> bool {
    slots().get(id).and_then(PluginSlot::running).is_some()
}

/// 도는 플러그인 id (설치 순서)
pub fn running_ids() -> Vec<String> {
    let map = slots();
    let mut v: Vec<(&String, usize)> = map.iter().filter_map(|(k, s)| s.running().map(|a| (k, a.seq))).collect();
    v.sort_by_key(|(_, s)| *s);
    v.into_iter().map(|(k, _)| k.clone()).collect()
}

pub fn settings_decl(id: &str) -> Vec<super::manifest::PluginSettingField> {
    slots().get(id).and_then(PluginSlot::running).map(|a| a.settings.clone()).unwrap_or_default()
}

pub fn name_of(id: &str) -> Option<String> {
    slots().get(id).and_then(PluginSlot::running).map(|a| a.name.clone())
}

pub fn has_permission(id: &str, permission: &str) -> bool {
    slots().get(id).and_then(PluginSlot::running).is_some_and(|a| a.granted.contains(permission))
}

pub fn log(id: &str, level: &str, message: &str) {
    slots().entry(id.to_string()).or_default().push_log(level, message);
}

pub fn log_of(id: &str) -> Vec<PluginLogEntry> {
    slots().get(id).map(|s| s.log.iter().cloned().collect()).unwrap_or_default()
}

pub fn is_suspended(id: &str) -> bool {
    slots().get(id).is_some_and(PluginSlot::is_suspended)
}

/// 멈춤을 풀어 다시 시작할 수 있게 (사용자가 다시 켤 때)
pub fn clear_suspension(id: &str) {
    if let Some(slot) = slots().get_mut(id) {
        if slot.is_suspended() {
            slot.status = RuntimeStatus::Stopped;
        }
        slot.errors.clear();
    }
}

fn prune(q: &mut VecDeque<Instant>, window: Duration, now: Instant) {
    while q.front().is_some_and(|t| now.duration_since(*t) > window) {
        q.pop_front();
    }
}

/// 오류 하나 기록. 1분에 너무 많으면 원자적으로 Suspended로 전이하고 true
pub fn record_error(id: &str, message: &str) -> bool {
    let now = Instant::now();
    let mut map = slots();
    let slot = map.entry(id.to_string()).or_default();
    slot.push_log("error", message);
    slot.errors.push_back(now);
    prune(&mut slot.errors, Duration::from_secs(60), now);
    if !slot.is_suspended() && slot.errors.len() >= MAX_ERRORS_PER_MIN {
        slot.status = RuntimeStatus::Suspended;
        slot.push_log("error", "오류가 너무 많아 이번 실행 동안 멈춤");
        return true;
    }
    false
}

/// 호출 전 확인: 도는 중인가, 멈추지 않았나, 알려진 메서드인가, 권한, 초당 호출 수 (단일 락에서 원자 검사)
pub fn check_call(id: &str, method: &str) -> Result<()> {
    let refuse = |msg: String| AppError::validation(msg, Some(serde_json::json!({ "plugin": id, "method": method })));
    let now = Instant::now();
    let mut map = slots();
    let Some(slot) = map.get_mut(id) else {
        return Err(refuse(format!("플러그인이 실행 중이 아님: {id}")));
    };
    let granted = match &slot.status {
        RuntimeStatus::Suspended => return Err(refuse(format!("멈춘 플러그인: {id}"))),
        RuntimeStatus::Stopped => return Err(refuse(format!("플러그인이 실행 중이 아님: {id}"))),
        RuntimeStatus::Running(a) => &a.granted,
    };
    let Some(need) = required_permission(method) else {
        return Err(refuse(format!("없는 메서드: {method}")));
    };
    if let Some(p) = need {
        if !granted.contains(p) {
            return Err(AppError::validation(
                format!("권한이 없음: {method}에는 '{p}' 권한이 필요"),
                Some(serde_json::json!({ "plugin": id, "method": method, "permission": p })),
            ));
        }
    }
    prune(&mut slot.calls, Duration::from_secs(1), now);
    if slot.calls.len() >= MAX_CALLS_PER_SEC {
        return Err(refuse(format!("호출이 너무 잦음 (초당 {MAX_CALLS_PER_SEC}번까지)")));
    }
    slot.calls.push_back(now);
    Ok(())
}

pub fn app_info(id: &str) -> serde_json::Value {
    let a = slots().get(id).and_then(PluginSlot::running).cloned();
    serde_json::json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "apiVersion": API_VERSION,
        "pluginId": id,
        "version": a.as_ref().map(|a| a.version.clone()),
        "permissions": a.map(|a| a.granted.into_iter().collect::<Vec<_>>()).unwrap_or_default(),
    })
}

// ---------------------------------------------------------------------------
// 서빙
// ---------------------------------------------------------------------------

/// 플러그인 iframe에 넣는 SDK. 부모(앱 화면)에게만 postMessage로 묻고, 부모가 준 답만 받는다.
pub const SDK_JS: &str = r#"(()=>{"use strict";
let seq=0;const pending=new Map();
addEventListener("message",e=>{if(e.source!==parent)return;const d=e.data;if(!d||d.type!=="sc-plugin-reply")return;const p=pending.get(d.id);if(!p)return;pending.delete(d.id);clearTimeout(p.t);if(d.error){const err=new Error(String(d.error.message||"error"));err.code=d.error.code;p.reject(err)}else p.resolve(d.ok)});
const call=(method,args)=>new Promise((resolve,reject)=>{const id=++seq;const t=setTimeout(()=>{pending.delete(id);reject(new Error("응답 없음: "+method))},15000);pending.set(id,{resolve,reject,t});parent.postMessage({type:"sc-plugin-call",id,method:String(method),args:args===undefined?null:args},"*")});
const handlers=new Map();
addEventListener("message",async e=>{if(e.source!==parent)return;const d=e.data;if(!d||d.type!=="sc-plugin-event")return;const h=handlers.get(d.event);let r;try{r={type:"sc-plugin-event-reply",id:d.id,ok:h?((await h(d.data))??null):null};parent.postMessage(r,"*")}catch(err){parent.postMessage({type:"sc-plugin-event-reply",id:d.id,error:{message:String(err&&err.message||err)}},"*")}});
addEventListener("message",e=>{if(e.source!==parent)return;const d=e.data;if(!d||d.type!=="sc-plugin-theme")return;let st=document.getElementById("sc-theme");if(!st){st=document.createElement("style");st.id="sc-theme";(document.head||document.documentElement).prepend(st)}st.textContent=String(d.css||"").replace(/</g,"")});
const fmt=a=>a.map(x=>{if(typeof x==="string")return x;try{return JSON.stringify(x)}catch(_){return String(x)}}).join(" ").slice(0,2000);
addEventListener("error",e=>{call("report",{message:String(e.message||e.error||"error")}).catch(()=>{})});
addEventListener("unhandledrejection",e=>{const r=e.reason;call("report",{message:"처리 안 된 오류: "+String(r&&r.message||r)}).catch(()=>{})});
window.sandcastle=Object.freeze({apiVersion:1,call,
on:(event,fn)=>{if(typeof fn!=="function")throw new Error("handler가 함수가 아님");handlers.set(String(event),fn)},
log:(...a)=>call("log",{level:"info",message:fmt(a)}),
warn:(...a)=>call("log",{level:"warn",message:fmt(a)}),
app:Object.freeze({info:()=>call("app.info"),context:()=>call("app.context")}),
settings:Object.freeze({get:()=>call("settings.get")}),
ai:Object.freeze({generate:(prompt,o)=>call("ai.generate",Object.assign({},o||{},{prompt}))}),
storage:Object.freeze({get:k=>call("storage.get",{key:k}),set:(k,v)=>call("storage.set",{key:k,value:v===undefined?null:v}),delete:k=>call("storage.delete",{key:k}),keys:()=>call("storage.keys")}),
data:Object.freeze({
characters:Object.freeze({list:()=>call("data.character.list"),get:id=>call("data.character.get",{id}),propose:(id,changes,reason)=>call("data.character.propose",{id,changes,reason})}),
personas:Object.freeze({list:()=>call("data.persona.list"),get:id=>call("data.persona.get",{id}),propose:(id,changes,reason)=>call("data.persona.propose",{id,changes,reason})}),
lorebooks:Object.freeze({list:()=>call("data.lorebook.list"),get:id=>call("data.lorebook.get",{id}),propose:(id,changes,reason)=>call("data.lorebook.propose",{entity:"book",id,changes,reason}),proposeEntry:(id,changes,reason)=>call("data.lorebook.propose",{entity:"entry",id,changes,reason}),proposeNewEntry:(bookId,changes,reason)=>call("data.lorebook.propose",{entity:"entry",op:"create",parentId:bookId,changes,reason})}),
chats:Object.freeze({list:o=>call("data.chat.list",o||{}),messages:(conversationId,o)=>call("data.chat.messages",Object.assign({},o||{},{conversationId})),proposeMessage:(id,content,reason)=>call("data.chat.propose",{id,changes:{content},reason})})})});
})();"#;

fn csp(id: &str) -> String {
    let o = origin();
    let own = format!("{o}/{id}/");
    format!(
        "default-src 'none'; script-src {o}/__sdk.js {own}; style-src {own} 'unsafe-inline'; img-src {own} data: blob:; \
font-src {own} data:; media-src {own} data: blob:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri {own}; object-src 'none'"
    )
}

fn host_document(id: &str, main: &str) -> String {
    let o = origin();
    // main은 manifest 검사(safe_rel_path)를 통과한 상대 경로라 따옴표·꺾쇠가 없지만, 그래도 HTML 특수문자를 막는다
    let main: String = main.chars().filter(|c| !matches!(c, '"' | '<' | '>' | '&' | '\'')).collect();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{id}</title>\
<script src=\"{o}/__sdk.js\"></script><script src=\"{o}/{id}/{main}\"></script></head><body></body></html>"
    )
}

fn content_type(rel: &str) -> &'static str {
    match Path::new(rel).extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        _ => "application/octet-stream",
    }
}

fn respond(status: StatusCode, ctype: &str, csp: Option<&str>, body: Vec<u8>) -> Response<Vec<u8>> {
    let mut b = Response::builder()
        .status(status)
        .header("Content-Type", ctype)
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store");
    if let Some(c) = csp {
        b = b.header("Content-Security-Policy", c);
    }
    b.body(body).unwrap_or_else(|_| Response::new(Vec::new()))
}

fn not_found() -> Response<Vec<u8>> {
    respond(
        StatusCode::NOT_FOUND,
        "text/plain; charset=utf-8",
        Some("default-src 'none'"),
        b"not found".to_vec(),
    )
}

/// 프로토콜 처리. 도는 플러그인의 것만 준다
pub fn handle(req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let path = req.uri().path().trim_start_matches('/');
    let path = percent_decode(path);
    if path == "__sdk.js" {
        return respond(StatusCode::OK, "text/javascript; charset=utf-8", None, SDK_JS.as_bytes().to_vec());
    }
    let Some((id, rel)) = path.split_once('/') else {
        return not_found();
    };
    let Some(a) = slots().get(id).and_then(PluginSlot::running).cloned() else {
        return not_found();
    };
    let csp = csp(id);
    if rel == "__host" {
        return respond(StatusCode::OK, "text/html; charset=utf-8", Some(&csp), host_document(id, &a.main).into_bytes());
    }
    if let Some(pid) = rel.strip_prefix("__panel/") {
        let Some(page) = a.panels.get(pid) else {
            return not_found();
        };
        let file = a.dir.join(page);
        let (Ok(real), Ok(root)) = (file.canonicalize(), a.dir.canonicalize()) else {
            return not_found();
        };
        if !real.starts_with(&root) {
            return not_found();
        }
        let Ok(html) = std::fs::read_to_string(&real) else {
            return not_found();
        };
        // 페이지의 상대 경로(css·js·그림)가 플러그인 폴더를 가리키게 <base>를, 맨 앞에 SDK를 넣는다
        let dir = page.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
        let head = format!("<base href=\"{}/{id}/{dir}\"><script src=\"{}/__sdk.js\"></script>", origin(), origin());
        let doc = match html.to_ascii_lowercase().find("<head>") {
            Some(i) => format!("{}{head}{}", &html[..i + 6], &html[i + 6..]),
            None => format!("{head}{html}"),
        };
        return respond(StatusCode::OK, "text/html; charset=utf-8", Some(&csp), doc.into_bytes());
    }
    if !super::manifest::safe_rel_path(rel) || !package::allowed(rel) || rel.split('/').any(|s| s.starts_with('.')) {
        return not_found();
    }
    let file = a.dir.join(rel);
    // 링크로 폴더 밖을 가리키지 못하게 실제 경로가 플러그인 폴더 안인지 본다
    let (Ok(real), Ok(root)) = (file.canonicalize(), a.dir.canonicalize()) else {
        return not_found();
    };
    if !real.starts_with(&root) || !real.is_file() {
        return not_found();
    }
    match std::fs::read(&real) {
        Ok(bytes) => respond(StatusCode::OK, content_type(rel), Some(&csp), bytes),
        Err(_) => not_found(),
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
pub fn reset_for_test() {
    slots().clear();
}

/// 시험용: 자동 AI 호출과 후처리 방식을 바로 정한다
#[cfg(test)]
pub async fn ai_state_for_test_set(db: &sqlx::SqlitePool, id: &str, ai_auto: bool, mode: &str) {
    sqlx::query("UPDATE user_plugins SET ai_auto = ?, process_mode = ? WHERE id = ?")
        .bind(ai_auto as i64)
        .bind(mode)
        .bind(id)
        .execute(db)
        .await
        .unwrap();
}
