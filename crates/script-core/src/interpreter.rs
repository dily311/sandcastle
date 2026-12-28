use crate::{
    syntax::{self, Arg, Command},
    *,
};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use tavern::{Change, VariableState};

#[derive(Clone, Debug, Serialize)]
pub struct Participant {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct ScriptContext {
    pub story_id: String,
    pub channel: String,
    pub hook: ScriptHook,
    pub trigger_key: String,
    pub cause_seq: Option<i64>,
    pub clock_at_ms: i64,
    pub calendar_offset_minutes: i32,
    pub story_date: String,
    pub delta_ms: i64,
    pub days_passed: i32,
    pub jump_days: i32,
    pub place: String,
    pub prev_place: String,
    pub speakers: Vec<Participant>,
    pub audience: Vec<Participant>,
    pub user: String,
    pub recent_messages: Vec<String>,
    pub reply_text: String,
    pub reply_added_text: String,
    pub vars: VariableState,
    /// Fixed for a preview. Otherwise derived separately for every script.
    pub seed: Option<String>,
}
impl ScriptContext {
    pub fn seed_for(&self, id: &str) -> String {
        self.seed.clone().unwrap_or_else(|| {
            format!(
                "{:x}",
                Sha256::digest(json!([self.story_id, self.trigger_key, id]).to_string())
            )
        })
    }
    pub fn push_recent(&mut self, text: &str) {
        if self.recent_messages.len() >= 20 {
            self.recent_messages.remove(0);
        }
        self.recent_messages
            .push(text[..text.floor_char_boundary(4096)].to_owned());
    }
}

#[derive(Debug)]
pub struct Execution {
    pub status: ScriptRunStatus,
    pub reason: Option<&'static str>,
    pub effects: Vec<ScriptEffect>,
    pub duration_ms: u32,
    pub seed: String,
    pub pipe: String,
    pub prompt_bytes: usize,
}

type Result<T> = std::result::Result<T, &'static str>;
type Locals = BTreeMap<String, String>;

/// One budget and one transactional overlay per ordered list of scripts.
pub struct HookExecution<'a> {
    ctx: &'a ScriptContext,
    pub vars: VariableState,
    deadline: Instant,
    count: usize,
    prompts: usize,
}
impl<'a> HookExecution<'a> {
    pub fn new(ctx: &'a ScriptContext) -> Self {
        Self {
            ctx,
            vars: ctx.vars.clone(),
            deadline: Instant::now() + Duration::from_millis(200),
            count: 0,
            prompts: 0,
        }
    }

    pub fn run(&mut self, script: &StoryScriptData) -> Execution {
        self.run_with_budget(script, Duration::from_millis(50))
    }

    /// A single date shares one budget and overlay, even when scripts have different credit histories.
    pub fn run_for_jump(&mut self, script: &StoryScriptData, days: i32) -> Execution {
        self.execute(script, Duration::from_millis(50), days)
    }
    fn run_with_budget(&mut self, script: &StoryScriptData, budget: Duration) -> Execution {
        self.execute(script, budget, self.ctx.jump_days)
    }
    fn execute(&mut self, script: &StoryScriptData, budget: Duration, jump_days: i32) -> Execution {
        use ScriptRunStatus::{Cancelled, Denied, Error, Skipped, Timeout};
        let start = Instant::now();
        self.count += 1;
        let seed = self.ctx.seed_for(&script.logical_id);
        let mut result = Execution {
            status: Skipped,
            reason: None,
            effects: vec![],
            duration_ms: 0,
            seed: seed.clone(),
            pipe: String::new(),
            prompt_bytes: 0,
        };
        if self.count > 16 {
            result.reason = Some("hook_script_limit");
            return result;
        }
        if start >= self.deadline {
            result.reason = Some("hook_timeout");
            return result;
        }
        let mut vm = Vm {
            ctx: self.ctx,
            jump_days,
            permissions: &script.permissions,
            vars: self.vars.clone(),
            scopes: vec![Locals::new()],
            effects: vec![],
            steps: 0,
            bytes: 0,
            prompts: 0,
            deadline: self.deadline.min(start + budget),
            seed,
            draws: 0,
            cancelled: false,
        };
        let mut execute = || {
            if !script
                .watch_vars
                .iter()
                .all(|k| script.permissions.can_read(k))
            {
                return Err("read_denied");
            }
            script.validate().map_err(|_| "invalid_definition")?;
            let pipe = match script.language {
                ScriptLanguage::Stscript => {
                    let commands = syntax::parse(&mut script.code.as_str(), 0)?;
                    vm.run(&commands, String::new())?
                }
                ScriptLanguage::Javascript => {
                    let (effects, deadline) = javascript::run(
                        script,
                        vm.ctx,
                        &vm.vars,
                        jump_days,
                        &vm.seed,
                        self.deadline,
                        budget,
                    )?;
                    vm.deadline = deadline;
                    for effect in effects {
                        vm.emit(effect)?;
                    }
                    String::new()
                }
            };
            vm.check_time()?;
            Ok(pipe)
        };
        match execute() {
            Ok(pipe) => {
                result.status = if vm.cancelled {
                    Cancelled
                } else {
                    ScriptRunStatus::Ok
                };
                result.pipe = pipe;
                if vm.prompts > 1024 || self.prompts + vm.prompts > 2048 {
                    result.reason = Some("prompt_byte_limit");
                    vm.effects
                        .retain(|e| !matches!(e, ScriptEffect::Prompt { .. }));
                } else {
                    self.prompts += vm.prompts
                }
                result.effects = vm.effects;
                self.vars = vm.vars;
            }
            Err(reason) => {
                result.reason = Some(reason);
                result.status = match reason {
                    "timeout" => Timeout,
                    "read_denied" | "effect_denied" => Denied,
                    _ => Error,
                };
            }
        }
        result.prompt_bytes = vm.prompts;
        result.duration_ms = start.elapsed().as_millis() as u32;
        result
    }
}

struct Vm<'a> {
    jump_days: i32,
    ctx: &'a ScriptContext,
    permissions: &'a ScriptPermissions,
    vars: VariableState,
    scopes: Vec<Locals>,
    effects: Vec<ScriptEffect>,
    steps: u32,
    bytes: usize,
    prompts: usize,
    deadline: Instant,
    seed: String,
    draws: u32,
    cancelled: bool,
}

impl ScriptEffect {
    pub fn variable_change(&self) -> Option<Change> {
        match self {
            Self::Set { key, value } => Some(Change::set(key, value.clone())),
            Self::Add { key, delta } => Some(Change::add(key, *delta)),
            _ => None,
        }
    }
    fn allowed(&self, h: ScriptHook, p: &ScriptPermissions) -> bool {
        use ScriptHook::*;
        let narrate = matches!(
            h,
            Manual | StoryCreated | ClockChanged | DayChanged | PlaceChanged
        );
        match self {
            Self::Notice { .. } => p.emit_notice,
            Self::Narrate { .. } => narrate && p.emit_narrate,
            Self::Draft { literal, .. } => {
                *literal && matches!(h, Manual | BeforeSend) && p.suggest_draft
            }
            Self::Prompt { .. } => h == BeforeGenerate && p.inject_prompt,
            Self::CancelSend { .. } => h == BeforeSend && p.block_send,
            Self::Add { key, .. } | Self::Set { key, .. } => {
                p.can_write(key) && (narrate || matches!(h, AfterReply | VariablesChanged))
            }
        }
    }
}
fn bounded(s: String) -> Result<String> {
    if s.len() > 16384 {
        Err("value_limit")
    } else {
        Ok(s)
    }
}
fn numeric(s: &str) -> Result<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or("number")
}
impl Vm<'_> {
    fn check_time(&self) -> Result<()> {
        if Instant::now() >= self.deadline {
            Err("timeout")
        } else {
            Ok(())
        }
    }
    fn step(&mut self) -> Result<()> {
        self.check_time()?;
        self.steps += 1;
        if self.steps > 2000 {
            return Err("step_limit");
        }
        Ok(())
    }
    fn emit(&mut self, e: ScriptEffect) -> Result<Option<String>> {
        use ScriptEffect::*;
        if !e.allowed(self.ctx.hook, self.permissions) {
            return Err("effect_denied");
        }
        if self.effects.len() >= 32 {
            return Err("effect_limit");
        }
        self.bytes += match &e {
            Notice { text } if text.len() > 500 => return Err("notice_limit"),
            Prompt { text } => {
                self.prompts += text.len();
                text.len()
            }
            Draft { text, .. }
            | Narrate { text }
            | Notice { text }
            | CancelSend { reason: text } => text.len(),
            Set { key, value } => key.len() + tavern::text(value).len(),
            Add { key, .. } => key.len(),
        };
        if self.bytes > 8192 {
            return Err("effect_byte_limit");
        }
        let mut out = None;
        if let Some(change) = e.variable_change() {
            // Arithmetic returns the new value through the pipe, so requires read permission.
            if let Add { key, .. } = &e {
                if !self.permissions.can_read(key) {
                    return Err("read_denied");
                }
            }
            let applied = self
                .vars
                .apply_checked(&change, true)
                .ok_or("invalid_variable")?;
            out = Some(bounded(tavern::text(&applied.to))?);
        }
        self.cancelled |= matches!(e, CancelSend { .. });
        self.effects.push(e);
        Ok(out)
    }
    fn read(&self, k: &str) -> Result<String> {
        if !self.permissions.can_read(k) {
            return Err("read_denied");
        }
        bounded(
            self.vars
                .get(k)
                .as_ref()
                .map(tavern::text)
                .unwrap_or_default(),
        )
    }
    fn local(&self, k: &str) -> Option<&String> {
        self.scopes.iter().rev().find_map(|scope| scope.get(k))
    }
    fn operand(&self, s: &str) -> Result<String> {
        if !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            if let Some(v) = self.local(s) {
                return Ok(v.clone());
            }
            if self.vars.values.contains_key(s) || self.vars.defs.contains_key(s) {
                return self.read(s);
            }
        }
        Ok(s.into())
    }
    fn expand(&self, mut src: &str, pipe: &str) -> Result<String> {
        let mut out = String::new();
        while let Some((before, tail)) = src.split_once("{{") {
            let Some((name, after)) = tail.split_once("}}") else {
                break;
            };
            out.push_str(before);
            let (name, arg) = name.split_once("::").unwrap_or((name, ""));
            let ctx = self.ctx;
            let value = match name.trim().to_ascii_lowercase().as_str() {
                "pipe" => pipe.to_owned(),
                "getvar" => self.read(arg.trim())?,
                "var" => self.local(arg.trim()).cloned().unwrap_or_default(),
                "char" => ctx
                    .speakers
                    .first()
                    .map(|p| p.name.clone())
                    .unwrap_or_default(),
                "user" => ctx.user.clone(),
                "place" => ctx.place.clone(),
                "date" => ctx.story_date.clone(),
                "time" => {
                    let m = (ctx.clock_at_ms.div_euclid(60000)
                        + i64::from(ctx.calendar_offset_minutes))
                    .rem_euclid(1440);
                    format!("{:02}:{:02}", m / 60, m % 60)
                }
                "input" if ctx.hook == ScriptHook::BeforeSend => ctx.reply_text.clone(),
                "prevplace" => ctx.prev_place.clone(),
                "deltams" => ctx.delta_ms.to_string(),
                "dayspassed" => ctx.days_passed.to_string(),
                "jumpdays" => self.jump_days.to_string(),
                _ => src[before.len()..src.len() - after.len()].to_owned(),
            };
            if out.len() + value.len() > 16384 {
                return Err("value_limit");
            }
            out.push_str(&value);
            src = after;
        }
        out.push_str(src);
        bounded(out)
    }
    fn eval(&mut self, arg: &Arg, pipe: &str) -> Result<String> {
        match arg {
            Arg::Text(s) => self.expand(s, pipe),
            Arg::Block(body, _) => {
                self.scopes.push(Locals::new());
                let value = self.run(body, pipe.to_owned());
                self.scopes.pop();
                value
            }
        }
    }
    fn named(&mut self, c: &Command, name: &str, pipe: &str) -> Result<String> {
        match c.named.get(name) {
            Some(arg) => self.eval(arg, pipe),
            None => Ok(String::new()),
        }
    }
    fn condition(&mut self, c: &Command, pipe: &str) -> Result<bool> {
        let left = self.named(c, "left", pipe)?;
        let right = self.named(c, "right", pipe)?;
        let a = self.operand(&left)?;
        let b = self.operand(&right)?;
        let cmp = match (numeric(&a), numeric(&b)) {
            (Ok(x), Ok(y)) => x.partial_cmp(&y).ok_or("number")?,
            _ => a.cmp(&b),
        };
        Ok(match self.named(c, "rule", pipe)?.as_str() {
            "" | "eq" => cmp.is_eq(),
            "neq" => !cmp.is_eq(),
            "gt" => cmp.is_gt(),
            "lt" => cmp.is_lt(),
            "lte" => !cmp.is_gt(),
            "gte" => !cmp.is_lt(),
            "in" => a.contains(&b),
            "nin" => !a.contains(&b),
            "not" => matches!(a.as_str(), "" | "false" | "0"),
            _ => return Err("rule"),
        })
    }
    fn run(&mut self, cmds: &[Command], mut pipe: String) -> Result<String> {
        for cmd in cmds {
            if self.cancelled {
                break;
            }
            self.step()?;
            if cmd.reset {
                pipe.clear()
            }
            match cmd.name.as_str() {
                "while" => {
                    let Some(body @ Arg::Block(_, false)) = &cmd.rest else {
                        return Err("loop_closure");
                    };
                    let input = pipe.clone();
                    let mut n = 0;
                    while !self.cancelled && self.condition(cmd, &input)? {
                        self.step()?;
                        if n >= 200 {
                            return Err("loop_limit");
                        }
                        n += 1;
                        pipe = self.eval(body, &pipe)?;
                    }
                }
                "if" => {
                    let branch = if self.condition(cmd, &pipe)? {
                        cmd.rest.as_ref()
                    } else {
                        cmd.named.get("else")
                    };
                    if let Some(arg) = branch {
                        pipe = self.eval(arg, &pipe)?
                    }
                }
                _ => {
                    let key = self.named(cmd, "key", &pipe)?;
                    let arg = match &cmd.rest {
                        Some(Arg::Block(_, false)) => return Err("unexpected_closure"),
                        Some(arg) => self.eval(arg, &pipe)?,
                        None => pipe.clone(),
                    };
                    if self.cancelled {
                        break;
                    }
                    if let Some(next) = self.command(cmd, key.trim(), arg)? {
                        pipe = bounded(next)?
                    }
                }
            }
        }
        Ok(pipe)
    }
    fn command(&mut self, c: &Command, key: &str, arg: String) -> Result<Option<String>> {
        use ScriptEffect::*;
        let name = c.name.as_str();
        let k = if key.is_empty() { arg.trim() } else { key };
        let effect = match name {
            "getvar" => return self.read(k).map(Some),
            "setvar" => Set {
                key: key.into(),
                value: Value::String(arg),
            },
            "addvar" => {
                let current = self.read(key)?;
                if let Ok(mut list) = serde_json::from_str::<Vec<Value>>(&current) {
                    list.push(serde_json::from_str(&arg).unwrap_or(Value::String(arg)));
                    Set {
                        key: key.into(),
                        value: Value::String(bounded(Value::Array(list).to_string())?),
                    }
                } else if let Some(delta) = numeric(&arg)
                    .ok()
                    .filter(|_| current.is_empty() || numeric(&current).is_ok())
                {
                    Add {
                        key: key.into(),
                        delta,
                    }
                } else {
                    Set {
                        key: key.into(),
                        value: Value::String(bounded(current + &arg)?),
                    }
                }
            }
            "incvar" | "decvar" => Add {
                key: k.into(),
                delta: if name == "incvar" { 1.0 } else { -1.0 },
            },
            "let" | "var" => {
                let (key, value) = if key.is_empty() {
                    arg.split_once(char::is_whitespace)
                        .map_or((arg.as_str(), None), |(k, v)| (k, Some(v.trim_start())))
                } else {
                    (key, c.rest.as_ref().map(|_| arg.as_str()))
                };
                if key.is_empty() {
                    return Err("local_key");
                }
                if name == "var" && value.is_none() {
                    return Ok(Some(self.local(key).cloned().unwrap_or_default()));
                }
                let scope = if name == "let" || self.local(key).is_none() {
                    self.scopes.last_mut()
                } else {
                    self.scopes.iter_mut().rev().find(|s| s.contains_key(key))
                };
                scope
                    .ok_or("unknown_local")?
                    .insert(key.into(), value.unwrap_or_default().into());
                if self.scopes.iter().map(Locals::len).sum::<usize>() > 64
                    || self
                        .scopes
                        .iter()
                        .flatten()
                        .map(|(k, v)| k.len() + v.len())
                        .sum::<usize>()
                        > 65536
                {
                    return Err("locals_limit");
                }
                return Ok(None);
            }
            "add" | "sub" | "mul" | "div" | "max" | "min" => {
                return self.math(name, &arg).map(Some)
            }
            "roll" => return self.roll(&arg).map(Some),
            "prompt" => Prompt { text: arg },
            "draft" => Draft {
                text: arg,
                literal: true,
            },
            "echo" => Notice { text: arg },
            "narrate" => Narrate { text: arg },
            "abort" => CancelSend { reason: arg },
            _ => return Err("unknown_command"),
        };
        self.emit(effect)
    }
    fn math(&self, name: &str, arg: &str) -> Result<String> {
        let parts: Vec<_> = if arg.starts_with('[') {
            serde_json::from_str::<Vec<Value>>(arg)
                .map_err(|_| "numbers")?
                .iter()
                .map(tavern::text)
                .collect()
        } else {
            arg.split_whitespace().map(str::to_owned).collect()
        };
        let mut xs = parts.iter().map(|p| numeric(&self.operand(p)?));
        let mut n = xs.next().ok_or("numbers")??;
        if name == "div" && xs.len() == 0 {
            return Err("numbers");
        }
        for (index, x) in xs.enumerate() {
            let x = x?;
            n = match name {
                "add" => n + x,
                "sub" => n - x,
                "mul" => n * x,
                "div" if index == 0 => n / x,
                "max" => n.max(x),
                "min" => n.min(x),
                _ => n,
            };
            if !n.is_finite() {
                return Err("number");
            }
        }
        Ok(n.to_string())
    }
    fn roll(&mut self, s: &str) -> Result<String> {
        let spec = s.to_ascii_lowercase().replace(char::is_whitespace, "");
        let (count, rest) = spec
            .split_once('d')
            .unwrap_or(("", if spec.is_empty() { "6" } else { &spec }));
        let n = if count.is_empty() {
            1
        } else {
            count.parse::<u32>().map_err(|_| "dice")?.min(100)
        };
        let (sides, modifier) = rest.split_at(rest.find(['+', '-']).unwrap_or(rest.len()));
        let sides = sides.parse::<u32>().ok().filter(|x| *x > 0).ok_or("dice")?;
        let mut total = if modifier.is_empty() {
            0
        } else {
            i64::from(modifier.parse::<i32>().map_err(|_| "dice")?)
        };
        for _ in 0..n {
            let hash = Sha256::new()
                .chain_update(&self.seed)
                .chain_update(self.draws.to_be_bytes())
                .finalize();
            self.draws += 1;
            let x = u64::from_be_bytes(hash[..8].try_into().map_err(|_| "dice")?);
            total += 1 + (x % u64::from(sides)) as i64;
        }
        Ok(total.to_string())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn ctx() -> ScriptContext {
        ScriptContext {
            story_id: "s".into(),
            channel: "scene".into(),
            hook: ScriptHook::Manual,
            trigger_key: "k".into(),
            cause_seq: None,
            clock_at_ms: 0,
            calendar_offset_minutes: 540,
            story_date: "1970-01-01".into(),
            delta_ms: 0,
            days_passed: 1,
            jump_days: 3,
            place: "pier".into(),
            prev_place: String::new(),
            speakers: vec![Participant {
                id: "y".into(),
                name: "Y".into(),
            }],
            audience: vec![],
            user: "A".into(),
            recent_messages: vec![],
            reply_text: String::new(),
            reply_added_text: String::new(),
            vars: Default::default(),
            seed: None,
        }
    }
    pub(crate) fn data(code: &str) -> StoryScriptData {
        StoryScriptData {
            schema_version: 1,
            logical_id: uuid::Uuid::nil().to_string(),
            language: ScriptLanguage::Stscript,
            hooks: vec![ScriptHook::Manual],
            channels: vec!["scene".into()],
            watch_vars: vec![],
            permissions: ScriptPermissions {
                read_vars: vec!["*".into()],
                write_vars: vec!["*".into()],
                emit_notice: true,
                emit_narrate: true,
                suggest_draft: true,
                inject_prompt: true,
                block_send: true,
            },
            code: code.into(),
        }
    }
    fn run(code: &str) -> Execution {
        HookExecution::new(&ctx()).run(&data(code))
    }
    #[test]
    fn shared_syntax() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/stscript_compat.json")).unwrap();
        for case in cases {
            let result = run(case["code"].as_str().unwrap());
            assert_eq!(result.status, ScriptRunStatus::Ok, "{case}: {result:?}");
            assert_eq!(result.pipe, case["pipe"], "{case}");
        }
        let a = run("/roll 10d20-3");
        assert_eq!(a.pipe, run("/roll 10d20-3").pipe);
        assert!((7..=197).contains(&a.pipe.parse::<i32>().unwrap()));
    }
    #[test]
    fn values_are_literal_and_recent_messages_are_bounded() {
        let mut c = ctx();
        for _ in 0..24 {
            c.push_recent(&"한".repeat(1500));
        }
        assert_eq!(c.recent_messages.len(), 20);
        assert_eq!(c.recent_messages[0].len(), 4095);
        let payload = "{{user}} | /setvar key=oops 1 :}";
        c.vars.values.insert("payload".into(), json!(payload));
        let r=HookExecution::new(&c).run(&data("/getvar payload | /draft {{pipe}} | /narrate {{getvar::payload}} | /echo {{char}} {{user}} {{time}} {{date}} {{place}} {{daysPassed}} {{jumpDays}}"));
        assert_eq!(
            r.effects,
            vec![
                ScriptEffect::Draft {
                    text: payload.into(),
                    literal: true
                },
                ScriptEffect::Narrate {
                    text: payload.into()
                },
                ScriptEffect::Notice {
                    text: "Y A 09:00 1970-01-01 pier 1 3".into()
                }
            ]
        );
    }
    #[test]
    fn permissions_cover_every_read_and_roll_back() {
        let c = ctx();
        let mut hook = HookExecution::new(&c);
        hook.run(&data("/setvar key=secret 42"));
        for code in [
            "/getvar secret",
            "/echo {{getvar::secret}}",
            "/if left=secret right=42 {: /echo yes :}",
            "/while left=0 right=secret {: /echo yes :}",
            "/sub secret 1",
            "/incvar secret",
            "/addvar key=secret 3",
            "/prompt no",
        ] {
            let mut d = data(&format!("/setvar key=x 1 | {code}"));
            d.permissions.read_vars.clear();
            let r = hook.run(&d);
            assert_eq!(r.status, ScriptRunStatus::Denied, "{code}");
            assert!(r.effects.is_empty());
            assert!(hook.vars.get("x").is_none());
        }
        let mut d = data("/echo ok");
        d.watch_vars.push("secret".into());
        d.permissions.read_vars.clear();
        assert_eq!(hook.run(&d).status, ScriptRunStatus::Denied);
        for code in ["/echo a", "/narrate a", "/draft a", "/setvar key=x 1"] {
            let mut d = data(code);
            d.permissions = ScriptPermissions::default();
            assert_eq!(hook.run(&d).status, ScriptRunStatus::Denied);
        }
    }
    #[test]
    fn script_writes_follow_tavern_validation_and_keep_the_overlay_atomic() {
        let mut c = ctx();
        c.vars.defs.insert(
            "hp".into(),
            tavern::VariableDef {
                key: "hp".into(),
                kind: tavern::VariableKind::Number,
                default: Some(json!(3)),
                min: Some(0.0),
                max: Some(9.0),
                max_step: Some(1.0),
                ai_write: false,
                ..Default::default()
            },
        );
        let mut hook = HookExecution::new(&c);
        assert_eq!(hook.run(&data("/setvar key=hp 50 | /getvar hp")).pipe, "9");
        assert_eq!(hook.run(&data("/addvar key=hp -20")).pipe, "0");
        for code in [
            "/incvar hp | /setvar key=hp nope",
            "/incvar hp | /div 1 0",
            "/incvar hp | /send no",
        ] {
            let r = hook.run(&data(code));
            assert_eq!(r.status, ScriptRunStatus::Error);
            assert!(r.effects.is_empty());
            assert_eq!(hook.vars.get("hp"), Some(json!(0)));
        }
    }

    #[test]
    fn matrix_and_prompt_limits() {
        let mut c = ctx();
        c.hook = ScriptHook::BeforeSend;
        let r = HookExecution::new(&c).run(&data("/draft a | /abort stop | /echo never"));
        assert_eq!(r.status, ScriptRunStatus::Cancelled);
        assert_eq!(r.effects.len(), 2);
        for hook in [
            ScriptHook::AfterReply,
            ScriptHook::VariablesChanged,
            ScriptHook::BeforeGenerate,
            ScriptHook::BeforeSend,
        ] {
            c.hook = hook;
            let r = HookExecution::new(&c).run(&data("/echo a | /narrate no"));
            assert_eq!(r.status, ScriptRunStatus::Denied);
            assert!(r.effects.is_empty());
        }
        c.hook = ScriptHook::BeforeGenerate;
        let mut hook = HookExecution::new(&c);
        let p = data(&format!("/prompt {}", "x".repeat(1024)));
        for _ in 0..2 {
            assert_eq!(hook.run(&p).effects.len(), 1);
        }
        assert_eq!(hook.run(&p).reason, Some("prompt_byte_limit"));
        assert_eq!(
            HookExecution::new(&c)
                .run(&data(&format!("/prompt {}", "한".repeat(342))))
                .reason,
            Some("prompt_byte_limit")
        );
    }
    #[test]
    fn resources_are_bounded() {
        let cases = [
            ("/while left=1 right=1 {: /add 1 :}".into(), "loop_limit"),
            ("/add 1|".repeat(2001), "step_limit"),
            (
                format!("{} /add 1 {}", "/if {: ".repeat(17), " :}".repeat(17)),
                "closure_depth",
            ),
            (
                format!(
                    "/let x {} | /var x | /let y {{{{pipe}}}}{{{{pipe}}}}",
                    "a".repeat(8200)
                ),
                "value_limit",
            ),
            (
                (0..65).map(|i| format!("/let k{i} x|")).collect(),
                "locals_limit",
            ),
            (
                format!(
                    "/let x {}|{}",
                    "a".repeat(12000),
                    (0..6)
                        .map(|i| format!("/let y{i} {{{{var::x}}}}|"))
                        .collect::<String>()
                ),
                "locals_limit",
            ),
            ("/echo x|".repeat(33), "effect_limit"),
            (
                format!("/narrate {}", "a".repeat(8193)),
                "effect_byte_limit",
            ),
            (format!("/echo {}", "한".repeat(167)), "notice_limit"),
        ];
        for (code, reason) in cases {
            let r = run(&code);
            assert_eq!(r.reason, Some(reason), "{reason}");
            assert!(r.effects.is_empty());
        }
        let c = ctx();
        let mut hook = HookExecution::new(&c);
        for _ in 0..16 {
            assert_eq!(hook.run(&data("/add 1")).status, ScriptRunStatus::Ok)
        }
        assert_eq!(hook.run(&data("/add 1")).reason, Some("hook_script_limit"));
        let mut hook = HookExecution::new(&c);
        let expired = hook.run_with_budget(&data("/setvar key=x 1"), Duration::ZERO);
        assert_eq!(expired.status, ScriptRunStatus::Timeout);
        assert!(expired.effects.is_empty() && hook.vars.get("x").is_none());
        hook.deadline = Instant::now();
        assert_eq!(hook.run(&data("/echo a")).reason, Some("hook_timeout"));
    }
}
