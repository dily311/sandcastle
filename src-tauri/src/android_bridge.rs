//! What only Android itself can do for the engine: keep secrets under a key it never hands out,
//! and ask the person before the app may reach devices on the local network.
use std::sync::OnceLock;

use jni::{
    objects::{GlobalRef, JByteArray, JClass, JString, JValue},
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
