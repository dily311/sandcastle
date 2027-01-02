use crate::{
    interpreter::tests::{ctx, data},
    *,
};
use ScriptRunStatus::*;

fn js(code: &str) -> StoryScriptData {
    StoryScriptData {
        language: ScriptLanguage::Javascript,
        ..data(code)
    }
}

#[test]
fn daily_recovery() {
    let mut c = ctx();
    c.hook = ScriptHook::DayChanged;
    c.vars.values.insert("체력".into(), json!(40));
    let mut h = HookExecution::new(&c);
    let d = js(r#"function run(ctx) {
      const hp = Number(ctx.vars.get("체력") ?? 0);
      return [{ type: "set", key: "체력", value: Math.min(100, hp + 40) }];
    }"#);
    for hp in [80, 100] {
        let r = h.run(&d);
        assert_eq!(r.status, Ok, "{r:?}");
        assert_eq!(h.vars.get("체력"), Some(json!(hp)));
    }
}

#[test]
fn frozen_snapshot_story_clock_and_repeatable_random() {
    let mut c = ctx();
    c.clock_at_ms = 1767225600123;
    c.push_recent("hello");
    let d = js(r#"
        function names(people) { return people.map(({name}) => name).join(","); }
        globalThis.run = ctx => {
            if (globalThis.used || ![ctx, ctx.vars, ctx.speakers, ctx.speakers[0], ctx.recentMessages].every(Object.isFrozen)) throw 1;
            globalThis.used = true;
            if (ctx.rand !== Math.random || Date.now() !== ctx.clockAtMs || +new Date() !== ctx.clockAtMs) throw 2;
            if (typeof process !== 'undefined' || typeof require !== 'undefined' ||
                typeof fetch !== 'undefined' || typeof setTimeout !== 'undefined' ||
                typeof eval !== 'undefined' || typeof Function !== 'undefined') throw 3;
            return [{type:'notice', text:names(ctx.speakers) + ctx.recentMessages[0]},
                    {type:'set', key:'draw', value:ctx.rand()},
                    {type:'set', key:'next', value:Math.random()},
                    {type:'set', key:'dice', value:ctx.roll(6)}];
        };
    "#);
    let run = |c: &ScriptContext| HookExecution::new(c).run(&d);
    let a = run(&c);
    assert_eq!(a.status, Ok, "{a:?}");
    assert_eq!(
        a.effects[0],
        ScriptEffect::Notice {
            text: "Yhello".into()
        }
    );
    assert_eq!(a.effects, run(&c).effects);
    for effect in &a.effects[1..3] {
        assert!(
            matches!(effect,ScriptEffect::Set{value,..} if (0.0..1.0).contains(&value.as_f64().unwrap()))
        );
    }
    c.trigger_key.push('2');
    assert_ne!(a.effects, run(&c).effects);
}

#[test]
fn mixed_overlay_is_permission_filtered() {
    let c = ctx();
    let mut h = HookExecution::new(&c);
    h.run(&data("/setvar key=secret 42 | /setvar key=hp 40"));
    let mut d = js(r#"
        const v = ctx.vars;
        if (v.has('secret') || v.get('secret') !== undefined || v.get('constructor') !== undefined ||
            v.keys().join() !== 'hp' || v.entries()[0][1] !== 40) throw 0;
        return [{type:'set',key:'hp',value:v.get('hp')+2}];
    "#);
    d.permissions.read_vars = vec!["hp".into()];
    let r = h.run(&d);
    assert_eq!(r.status, Ok, "{r:?}");
    assert_eq!(h.run(&data("/getvar hp")).pipe, "42");
}

#[test]
fn fails_closed() {
    for (hook, effect) in [
        (ScriptHook::Manual, "{type:'set',key:'secret',value:1}"),
        (ScriptHook::Manual, "{type:'narrate',text:'no'}"),
        (ScriptHook::AfterReply, "{type:'narrate',text:'no'}"),
        (ScriptHook::BeforeGenerate, "{type:'prompt',text:'no'}"),
        (ScriptHook::Manual, "{type:'bad'}"),
        (ScriptHook::Manual, "{type:'set',key:'x'}"),
        (
            ScriptHook::Manual,
            "{type:'notice',get text(){while(true){}}}",
        ),
        (ScriptHook::Manual, "{type:'notice',text:'ok',extra:true}"),
        (
            ScriptHook::Manual,
            "{type:'draft',text:'oops',literal:false}",
        ),
    ] {
        let mut c = ctx();
        c.hook = hook;
        let mut d = js(&format!(
            "return [{{type:'notice',text:'discard'}},{effect}];"
        ));
        d.permissions.write_vars.clear();
        d.permissions.emit_narrate = hook == ScriptHook::AfterReply;
        d.permissions.inject_prompt = false;
        let r = HookExecution::new(&c).run(&d);
        assert_eq!(r.status, Denied, "{effect}: {r:?}");
        assert!(r.effects.is_empty());
    }
}

#[test]
fn runaway_work_stops() {
    for code in [
        "while(true){}",
        "function f(){return f()} f()",
        "'x'.repeat(50_000_000)",
        "new Array(1e8)",
        "new [].constructor(1e8)",
        "const a=[]; a.length=1e8; JSON.stringify(a)",
        "Array.from({length:1e8})",
        "'x'.padStart(1e9)",
        "let s='a'; for(let i=0;i<25;i++) s+=s",
        "new Uint8Array(1e9)",
        "let a=[]; while(true) a.push({})",
        "(() => {}).constructor('return 1')()",
        "(async()=>{}).constructor('return 1')()",
        "import('file:///missing')",
    ] {
        let r = HookExecution::new(&ctx()).run(&js(code));
        assert!(matches!(r.status, Timeout | Error), "{code}: {r:?}");
        assert_ne!(r.reason, Some("js_worker"));
        assert!(r.effects.is_empty());
    }
}

#[test]
fn context_and_helpers_accept_indexing_unicode_and_template_literals() {
    let mut c = ctx();
    c.hook = ScriptHook::DayChanged;
    c.cause_seq = Some(7);
    c.delta_ms = 123;
    c.prev_place = "shore".into();
    let script = js(r#"
        if (ctx.storyId !== 's' || ctx.triggerKey !== 'k' || ctx.channel !== 'scene' ||
            ctx.hook !== 'day_changed' || ctx.causeSeq !== 7 || ctx.storyDate !== '1970-01-01' ||
            ctx.deltaMs !== 123 || ctx.daysPassed !== 1 || ctx.jumpDays !== 5 ||
            ctx.prevPlace !== 'shore' || ctx.place !== 'pier') throw Error();
        const numbers = Array.from({ length: 2 }, (_, i) => i + 2);
        const sum = Number(numbers[0]) + numbers[1];
        const label = '결과' + ` ${sum}`;
        return [{type: 'notice', text: label}, {type: 'add', key: 'x', delta: ctx.rollInt(1,1)}];
    "#);
    let mut h = HookExecution::new(&c);
    let r = h.run_for_jump(&script, 5);
    assert_eq!(r.status, Ok, "{r:?}");
    assert_eq!(
        r.effects[0],
        ScriptEffect::Notice {
            text: "결과 5".into()
        }
    );
    assert_eq!(h.vars.get("x"), Some(json!(1)));
}

#[test]
fn transient_allocations_trip_the_worker_high_water_mark() {
    std::thread::spawn(|| {
        super::heap::start();
        let bytes = vec![0_u8; 8 * 1024 * 1024 + 1];
        drop(std::hint::black_box(bytes));
        assert!(super::heap::exceeded());
    })
    .join()
    .unwrap();
    assert!(!super::heap::exceeded());
}

#[test]
fn budgets_and_cancellation_share_stscript_semantics() {
    let mut c = ctx();
    for (code, reason) in [
        (
            "return Array(33).fill({type:'notice',text:'a'})",
            "effect_limit",
        ),
        (
            "return [{type:'notice',text:'한'.repeat(167)}]",
            "notice_limit",
        ),
        (
            "return [{type:'narrate',text:'한'.repeat(2731)}]",
            "effect_byte_limit",
        ),
    ] {
        let r = HookExecution::new(&c).run(&js(code));
        assert_eq!(r.reason, Some(reason), "{r:?}");
        assert!(r.effects.is_empty());
    }
    c.hook = ScriptHook::BeforeSend;
    let r = HookExecution::new(&c).run(&js(
        "return [{type:'draft',literal:true,text:'ok'}, {type:'cancel_send',reason:'no'}]",
    ));
    assert_eq!(r.status, Cancelled);
    assert_eq!(r.effects.len(), 2);
    c.hook = ScriptHook::BeforeGenerate;
    let mut h = HookExecution::new(&c);
    assert_eq!(
        h.run(&data(&format!("/prompt {}", "x".repeat(1024))))
            .prompt_bytes,
        1024
    );
    let prompt = js("return [{type:'prompt',text:'x'.repeat(1024)}]");
    assert_eq!(h.run(&prompt).effects.len(), 1);
    assert_eq!(h.run(&prompt).reason, Some("prompt_byte_limit"));
    assert_eq!(
        HookExecution::new(&c)
            .run(&js("return [{type:'prompt',text:'한'.repeat(342)}]"))
            .reason,
        Some("prompt_byte_limit")
    );
}

#[test]
fn invalid_late_effect_rolls_back_and_empty_results_are_valid() {
    let c = ctx();
    let mut h = HookExecution::new(&c);
    let r = h.run(&js(
        "return [{type:'set',key:'x',value:1},{type:'prompt',text:'no'}]",
    ));
    assert_eq!(r.status, Denied);
    assert!(h.vars.get("x").is_none() && r.effects.is_empty());
    for code in ["return null", "function run() {}", "return []"] {
        let r = h.run(&js(code));
        assert_eq!(r.status, Ok, "{r:?}");
        assert!(r.effects.is_empty());
    }
}
