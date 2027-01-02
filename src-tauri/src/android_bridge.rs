//! What only Android itself can do for the engine: keep secrets under a key it never hands out,
//! and ask the person before the app may reach devices on the local network.
use std::sync::OnceLock;

use jni::{
    objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue},
    JNIEnv, JavaVM,
};
use provider_core::{ProviderError::SecretStoreError, SlotCipher};

struct Bridge {
    vm: JavaVM,
    class: GlobalRef,
}
static SECRET_BOX: OnceLock<Bridge> = OnceLock::new();
static LOCAL_NETWORK: OnceLock<Bridge> = OnceLock::new();

fn remember(env: &JNIEnv, class: &JClass, slot: &OnceLock<Bridge>) -> bool {
    match (env.get_java_vm(), env.new_global_ref(class)) {
        (Ok(vm), Ok(class)) => slot.set(Bridge { vm, class }).is_ok(),
        _ => false,
    }
}

/// Runs `call` on an attached thread. A thrown exception is cleared and reported as `None`.
fn with_class<T>(slot: &OnceLock<Bridge>, call: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>) -> Option<T> {
    let bridge = slot.get()?;
    let mut env = bridge.vm.attach_current_thread().ok()?;
    let class: &JClass = bridge.class.as_obj().into();
    let out = call(&mut env, class);
    if env.exception_check().unwrap_or(true) {
        let _ = env.exception_clear();
        return None;
    }
    out.ok()
}

struct Keystore;
impl Keystore {
    fn call(name: &str, data: &[u8]) -> provider_core::Result<Vec<u8>> {
        with_class(&SECRET_BOX, |env, class| {
            let input = env.byte_array_from_slice(data)?;
            let out = env.call_static_method(class, name, "([B)[B", &[JValue::Object(&input)])?.l()?;
            if out.is_null() {
                return Err(jni::errors::Error::NullPtr("SecretBox"));
            }
            env.convert_byte_array(JByteArray::from(out))
        })
        .ok_or(SecretStoreError)
    }
}
impl SlotCipher for Keystore {
    fn seal(&self, plain: &[u8]) -> provider_core::Result<Vec<u8>> {
        Self::call("seal", plain)
    }
    fn open(&self, sealed: &[u8]) -> provider_core::Result<Vec<u8>> {
        Self::call("open", sealed)
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dilly311_sandcastle_v3_SecretBox_install(env: JNIEnv, class: JClass) {
    if remember(&env, &class, &SECRET_BOX) {
        provider_core::install_slot_cipher(Box::new(Keystore));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_dilly311_sandcastle_v3_LocalNetwork_install(env: JNIEnv, class: JClass) {
    remember(&env, &class, &LOCAL_NETWORK);
}

/// Asks and waits for the answer, so never call it on the UI thread. `(granted, can ask again)`.
pub(crate) fn ensure_local_network() -> (bool, bool) {
    let answer = with_class(&LOCAL_NETWORK, |env, class| {
        let out = env.call_static_method(class, "ensure", "()Ljava/lang/String;", &[])?.l()?;
        let text: String = env.get_string(&JString::from(out))?.into();
        Ok(text)
    });
    match answer.as_deref() {
        Some("granted") => (true, false),
        Some("ask") => (false, true),
        _ => (false, false),
    }
}

use crate::music::{self, MusicFolderV1, MusicSourceV1, MusicYtStateEventV1};
use serde_json::{json, Value};

static MUSIC: OnceLock<Bridge> = OnceLock::new();
pub(crate) static MUSIC_APP: OnceLock<tauri::AppHandle> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_com_dilly311_sandcastle_v3_MusicBridge_install(env: JNIEnv, class: JClass) {
    remember(&env, &class, &MUSIC);
}

#[no_mangle]
pub extern "system" fn Java_com_dilly311_sandcastle_v3_AndroidYoutubeHost_report(mut env: JNIEnv, _host: JObject, input: JString) {
    use tauri::{Emitter, Manager};
    let Some(app) = MUSIC_APP.get() else {
        return;
    };
    let Some(state) = app.try_state::<crate::AppState>() else {
        return;
    };
    if !state.settings.get().music.allow_youtube_embed || state.lifecycle.is_draining_or_authorized() {
        return;
    }
    let Ok(raw) = env.get_string(&input) else {
        return;
    };
    let Ok(event) = serde_json::from_str::<MusicYtStateEventV1>(&String::from(raw)) else {
        return;
    };
    if matches!(event.state, -1..=3 | 5) && event.current_time >= 0. && event.duration >= 0. {
        let _ = app.emit("music://yt-state", event);
    }
}

fn music_call<T: serde::de::DeserializeOwned>(action: &str, value: Value) -> music::Result<T> {
    let text: String = with_class(&MUSIC, |env, class| {
        let cmd = env.new_string(action)?;
        let arg = env.new_string(value.to_string())?;
        let out = env
            .call_static_method(
                class,
                "call",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&cmd), JValue::Object(&arg)],
            )?
            .l()?;
        let text: String = env.get_string(&JString::from(out))?.into();
        Ok(text)
    })
    .ok_or("MUSIC_ANDROID_ERROR")?;
    serde_json::from_str(&text).map_err(|_| "MUSIC_ANDROID_ERROR")
}
pub fn pick(folder: bool) -> music::Result<Vec<(String, String)>> {
    music_call("pick", json!({"folder":folder}))
}
pub fn persist(uri: &str) -> music::Result<()> {
    music_call("persist", json!({"uri":uri}))
}
pub fn reconcile(keep: &std::collections::HashSet<&String>) {
    let _ = music_call::<()>("reconcile", json!({"keep":keep}));
}
pub fn release_all() {
    let _ = music_call::<()>("release", json!({}));
}
pub fn external(url: &str) -> music::Result<()> {
    music_call("external", json!({"url":url}))
}
pub fn youtube(cmd: &str, input: Value) -> music::Result<()> {
    let mut args = json!({"cmd":cmd,"input":input});
    if cmd == "open" {
        args["script"] = json!(crate::yt_bridge::PLAYER);
        args["token"] = json!(music::token());
    }
    music_call("youtube", args)
}

pub fn scan(folder: &MusicFolderV1, cancel: &std::sync::atomic::AtomicBool) -> music::Result<Vec<MusicSourceV1>> {
    let mut dirs = vec![(None::<String>, 0usize)];
    let mut count = 1;
    let mut files = 0;
    let mut found = vec![];
    while let Some((parent, depth)) = dirs.pop() {
        music::check_cancel(cancel)?;
        let children: Vec<(String, String, String, bool)> = music_call("children", json!({"uri":folder.path_or_uri,"parent":parent}))?;
        for (document_id, document_uri, file_name, is_dir) in children {
            music::check_cancel(cancel)?;
            if is_dir {
                if folder.recursive && depth < 4 {
                    count += 1;
                    if count > 500 {
                        return Err("MUSIC_LIMIT");
                    }
                    dirs.push((Some(document_id), depth + 1));
                }
            } else {
                files += 1;
                if files > 2000 {
                    return Err("MUSIC_LIMIT");
                }
                if music::mime(&file_name).is_some() {
                    found.push(MusicSourceV1::AndroidSafFolderFile {
                        folder_id: folder.id.clone(),
                        tree_uri: folder.path_or_uri.clone(),
                        document_id,
                        document_uri,
                        file_name,
                    });
                }
            }
        }
    }
    Ok(found)
}

#[derive(serde::Deserialize)]
pub struct SafFile {
    id: String,
    pub length: Option<u64>,
    pub seekable: bool,
}
impl SafFile {
    pub fn open(uri: &str) -> Result<Self, u16> {
        let reply: Value = music_call("open", json!({"uri":uri})).map_err(|_| 504u16)?;
        if let Some(status) = reply["error"].as_u64() {
            return Err(status as u16);
        }
        serde_json::from_value(reply).map_err(|_| 502)
    }
    pub fn read(&self, start: u64, len: usize) -> Result<Vec<u8>, u16> {
        with_class(&MUSIC, |env, class| {
            let id = env.new_string(&self.id)?;
            let out = env
                .call_static_method(
                    class,
                    "read",
                    "(Ljava/lang/String;JI)[B",
                    &[JValue::Object(&id), JValue::Long(start as i64), JValue::Int(len as i32)],
                )?
                .l()?;
            env.convert_byte_array(JByteArray::from(out))
        })
        .ok_or(504)
    }
}
impl Drop for SafFile {
    fn drop(&mut self) {
        let _ = music_call::<()>("close", json!({"id":self.id}));
    }
}

static EPUB: OnceLock<Bridge> = OnceLock::new();

#[no_mangle]
pub extern "system" fn Java_com_dilly311_sandcastle_v3_EpubBridge_install(env: JNIEnv, class: JClass) {
    remember(&env, &class, &EPUB);
}

const UNAVAILABLE: &str = "EPUB_ANDROID_UNAVAILABLE";

fn epub_answer<T: serde::de::DeserializeOwned>(text: Option<String>) -> Result<T, &'static str> {
    let answer: Value = serde_json::from_str(&text.ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
    match answer["error"].as_str() {
        Some("EPUB_RECOVERY_PENDING") => Err("EPUB_RECOVERY_PENDING"),
        Some("EPUB_RECOVERY_NOT_FOUND") => Err("EPUB_RECOVERY_NOT_FOUND"),
        Some("EPUB_BUSY") => Err("EPUB_BUSY"),
        Some(_) => Err("EPUB_IO_ERROR"),
        None => serde_json::from_value(answer.get("ok").ok_or(UNAVAILABLE)?.clone()).map_err(|_| UNAVAILABLE),
    }
}

fn epub_call<T: serde::de::DeserializeOwned>(action: &str, value: Value) -> Result<T, &'static str> {
    epub_answer(with_class(&EPUB, |env, class| {
        let cmd = env.new_string(action)?;
        let arg = env.new_string(value.to_string())?;
        let out = env
            .call_static_method(
                class,
                "call",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&cmd), JValue::Object(&arg)],
            )?
            .l()?;
        let text: String = env.get_string(&JString::from(out))?.into();
        Ok(text)
    }))
}

#[derive(serde::Deserialize)]
pub struct SafCompletion {
    pub outcome: crate::ipc::EpubExportOutcomeV1,
    pub watching: bool,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
pub enum SafCreation {
    Done(SafCompletion),
    Open { uri: String },
}

pub fn epub_create(name: &str, bytes: u64) -> Result<SafCreation, &'static str> {
    epub_call("create", json!({"name": name, "bytes": bytes}))
}

/// Keep binary book data out of JSON. A null success means the next chunk is expected.
pub fn epub_write(uri: &str, chunk: &[u8], last: bool) -> Result<Option<SafCompletion>, &'static str> {
    epub_answer(with_class(&EPUB, |env, class| {
        let uri = env.new_string(uri)?;
        let data = env.byte_array_from_slice(chunk)?;
        let out = env
            .call_static_method(
                class,
                "writeChunk",
                "(Ljava/lang/String;[BZ)Ljava/lang/String;",
                &[JValue::Object(&uri), JValue::Object(&data), JValue::Bool(last.into())],
            )?
            .l()?;
        let text: String = env.get_string(&JString::from(out))?.into();
        Ok(text)
    }))
}

pub fn epub_abort(uri: &str, code: &str) -> Result<SafCompletion, &'static str> {
    epub_call("abort", json!({"uri": uri, "code": code}))
}

/// The Kotlin watcher signals only after join and grant cleanup. A lost JNI
/// response must not open the DB/settings gates while a writer might still run.
pub fn epub_watch(lease: crate::story_store::AndroidReservationLease) {
    tokio::task::spawn_blocking(move || {
        while epub_call::<()>("awaitIdle", json!({})).is_err() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        drop(lease);
    });
}

pub fn epub_recovery_get() -> Result<Option<crate::ipc::EpubAndroidRecoveryV1>, &'static str> {
    epub_call("recovery", json!({}))
}
pub fn epub_recovery_ack(report_id: &str) -> Result<(), &'static str> {
    epub_call("ack", json!({"reportId":report_id}))
}
pub fn epub_reset() -> Result<(), &'static str> {
    epub_call("reset", json!({}))
}
