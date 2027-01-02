//! One disposable Boa realm per invocation. No jobs are run and no user
//! object is coerced, stringified or otherwise called after evaluation.
use crate::{ScriptContext, ScriptEffect, StoryScriptData};
use boa_engine::{
    context::{time::FixedClock, HostHooks},
    error::RuntimeLimitError,
    job::IdleJobExecutor,
    js_string,
    module::IdleModuleLoader,
    property::{Attribute, PropertyKey},
    realm::Realm,
    Context, JsError, JsNativeError, JsObject, JsResult, JsString, JsValue, NativeFunction, Script,
    Source,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::pin,
    rc::Rc,
    sync::mpsc,
    task::{Context as TaskContext, Poll, Waker},
    time::{Duration, Instant},
};
use tavern::VariableState;

mod heap;
#[cfg(feature = "heap-probe")]
pub use heap::measure_thread_heap;
mod source;

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "effect_denied";

struct Sandbox;
impl HostHooks for Sandbox {
    fn ensure_can_compile_strings(
        &self,
        _: Realm,
        _: &[JsString],
        _: &JsString,
        _: bool,
        _: &mut Context,
    ) -> JsResult<()> {
        Err(JsNativeError::eval().into())
    }

    fn local_timezone_offset_seconds(&self, _: i64) -> i32 {
        0
    }

    fn max_buffer_size(&self, _: &mut Context) -> u64 {
        0
    }
}

pub(super) fn run(
    script: &StoryScriptData,
    ctx: &ScriptContext,
    vars: &VariableState,
    jump_days: i32,
    seed: &str,
    hook_deadline: Instant,
    budget: Duration,
) -> Result<(Vec<ScriptEffect>, Instant)> {
    let mut visible = BTreeMap::new();
    for key in vars.defs.keys().chain(vars.values.keys()) {
        if script.permissions.can_read(key) {
            if let Some(value) = vars.get(key) {
                visible.insert(key, value);
            }
        }
    }
    let hash = Sha256::digest(seed.as_bytes());
    let state = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let input = json!({
        "storyId": ctx.story_id, "channel": ctx.channel, "hook": ctx.hook,
        "triggerKey": ctx.trigger_key, "causeSeq": ctx.cause_seq,
        "clockAtMs": ctx.clock_at_ms, "storyDate": ctx.story_date,
        "deltaMs": ctx.delta_ms, "daysPassed": ctx.days_passed, "jumpDays": jump_days,
        "place": ctx.place, "prevPlace": ctx.prev_place, "speakers": ctx.speakers,
        "audience": ctx.audience, "recentMessages": ctx.recent_messages,
        "replyText": ctx.reply_text, "replyAddedText": ctx.reply_added_text,
        "vars": visible, "seed": seed, "state": state,
    });
    let clock = ctx.clock_at_ms;
    let code = format!(
        "(function(ctx) {{\"use strict\";\n{}\n;return typeof run === 'function' ? run(ctx) : undefined;\n}})(ctx)",
        script.code
    );
    // Boa's parser and native builtins use the Rust stack. Give them a
    // separate stack and GC arena even on small-stack Android/Tokio threads.
    // OS thread creation and trusted realm initialization count against
    // the hook. Arm both sides of the script watchdog before parsing its
    // first byte, so queueing under load cannot consume its execution slot.
    let (ready, started) = mpsc::sync_channel(1);
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("story-js".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let mut context = match initialize(clock, input) {
                Ok(context) => context,
                Err(reason) => {
                    let _ = ready.send(Err(reason));
                    return;
                }
            };
            let deadline = hook_deadline.min(Instant::now() + budget);
            if ready.send(Ok(deadline)).is_ok() {
                let _ = tx.send(execute(&code, &mut context, deadline));
            }
        })
        .map_err(|_| "js_worker")?;
    let deadline = receive(started, hook_deadline)?;
    Ok((receive(rx, deadline)?, deadline))
}

fn receive<T>(rx: mpsc::Receiver<Result<T>>, deadline: Instant) -> Result<T> {
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => "timeout",
            mpsc::RecvTimeoutError::Disconnected => "js_worker",
        })?
}

fn js_error(error: JsError) -> &'static str {
    if error.as_engine().is_some() {
        "timeout"
    } else {
        "js_error"
    }
}

fn initialize(clock: i64, input: Value) -> Result<Context> {
    heap::start();
    let mut context = Context::builder()
        .host_hooks(Rc::new(Sandbox))
        .clock(Rc::new(FixedClock::from_millis(clock as u64)))
        .module_loader(Rc::new(IdleModuleLoader))
        .job_executor(Rc::new(IdleJobExecutor))
        .build()
        .map_err(js_error)?;
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(4096);
    limits.set_recursion_limit(64);
    limits.set_stack_size_limit(2048);
    limits.set_backtrace_limit(8);

    let input = JsValue::from_json(&input, &mut context).map_err(js_error)?;
    context
        .register_global_property(js_string!("ctx"), input, Attribute::empty())
        .map_err(js_error)?;
    context
        .eval(Source::from_bytes(include_str!("javascript/bootstrap.js")))
        .map_err(js_error)?;
    Ok(context)
}

fn execute(code: &str, context: &mut Context, deadline: Instant) -> Result<Vec<ScriptEffect>> {
    check(deadline)?;
    let guard = NativeFunction::from_copy_closure(move |_, args, _| {
        let value = args.first().cloned().unwrap_or_default();
        if check(deadline).is_err() || value.as_string().is_some_and(|s| s.len() > 65536) {
            return Err(RuntimeLimitError::LoopIteration.into());
        }
        Ok(value)
    })
    .to_js_function(context.realm());
    context
        .register_global_property(js_string!(source::CHECK), guard, Attribute::empty())
        .map_err(js_error)?;
    let code = source::prepare(code)?;
    check(deadline)?;
    let script = Script::parse(Source::from_bytes(&code), None, context).map_err(js_error)?;
    let value = {
        // No I/O futures. Pending is Boa's cooperative opcode-budget yield.
        let mut task = TaskContext::from_waker(Waker::noop());
        let mut future = pin!(script.evaluate_async_with_budget(context, 16));
        let mut steps = 0;
        loop {
            check(deadline)?;
            steps += 1;
            if steps > 8192 {
                return Err("timeout");
            }
            if let Poll::Ready(result) = future.as_mut().poll(&mut task) {
                break result.map_err(js_error)?;
            }
        }
    };
    check(deadline)?;
    let result = effects(value, context)?;
    check(deadline)?;
    Ok(result)
}

fn check(deadline: Instant) -> Result<()> {
    if heap::exceeded() {
        return Err("js_heap_limit");
    }
    if deadline.saturating_duration_since(Instant::now()) <= Duration::from_millis(2) {
        return Err("timeout");
    }
    Ok(())
}

fn data(obj: &JsObject, key: &PropertyKey) -> Result<JsValue> {
    obj.borrow()
        .properties()
        .get(key)
        .and_then(|p| p.value().cloned())
        .ok_or(INVALID)
}

fn effects(value: JsValue, context: &mut Context) -> Result<Vec<ScriptEffect>> {
    if value.is_null_or_undefined() {
        return Ok(vec![]);
    }
    let array = value
        .as_object()
        .filter(JsObject::is_array)
        .ok_or(INVALID)?;
    let length = data(&array, &js_string!("length").into())?
        .as_number()
        .ok_or(INVALID)?;
    if length > 32.0 {
        return Err("effect_limit");
    }
    let mut result = Vec::new();
    for i in 0..length as u32 {
        let obj = data(&array, &i.into())?
            .as_object()
            .filter(JsObject::is_ordinary)
            .ok_or(INVALID)?;
        let keys = obj.own_property_keys(context).map_err(js_error)?;
        if keys.len() > 3 {
            return Err(INVALID);
        }
        let mut map = serde_json::Map::new();
        for key in keys {
            let PropertyKey::String(name) = &key else {
                return Err(INVALID);
            };
            if name.len() > 8 {
                return Err(INVALID);
            }
            let item = data(&obj, &key)?;
            let value = if let Some(text) = item.as_string() {
                if text.len() > 8192 {
                    return Err("effect_byte_limit");
                }
                Value::String(text.to_std_string().map_err(|_| INVALID)?)
            } else if let Some(n) = item.as_i32() {
                Value::from(n)
            } else if let Some(n) = item.as_number().filter(|n| n.is_finite()) {
                Value::from(n)
            } else if let Some(b) = item.as_boolean() {
                Value::Bool(b)
            } else {
                return Err(INVALID);
            };
            map.insert(name.to_std_string().map_err(|_| INVALID)?, value);
        }
        result.push(serde_json::from_value(Value::Object(map)).map_err(|_| INVALID)?);
    }
    Ok(result)
}
