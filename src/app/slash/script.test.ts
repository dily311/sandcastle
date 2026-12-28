import { describe, expect, it } from "vitest";
import compat from "../../../crates/script-core/tests/fixtures/stscript_compat.json?raw";
import { environment } from "./commands";
import { fakePlace } from "./fakePlace";
import { compare, LITERAL, parseCommand, parseScript, runScript, ScriptError, Tainted, VAR_DATA, type Handler, type ScriptEnv } from "./script";

// 사용자가 빠른 답장에 쓰는 스크립트
const QUICK = `/input 빠르게 지시할 내용은? | /setvar key=user_topic {{pipe}} ||

/if left={{getvar::user_topic}} right="" rule=eq {:
/echo color=blue "생성을 취소하였습니다." |
/abort
:} ||

/gen 프롬프트 내용 : {{getvar::user_topic}} | /sendas name="{{char}}"`;

/** 가짜 앱: 입력 값, 변수, 남긴 일 */
function fakeApp(input: string) {
	const vars: Record<string, string> = {};
	const log: string[] = [];
	const text = (v: unknown) => (typeof v === "string" ? v : "");
	const commands: Record<string, Handler> = {
		input: () => input,
		setvar: ({ named, unnamed }) => {
			vars[text(named.key)] = text(unnamed);
		},
		getvar: ({ unnamed }) => vars[text(unnamed)] ?? "",
		echo: ({ named, unnamed }) => void log.push(`echo(${text(named.color)}): ${text(unnamed)}`),
		gen: ({ unnamed }) => `AI가 쓴 글 [${text(unnamed)}]`,
		sendas: ({ named, unnamed }) => void log.push(`sendas(${text(named.name)}): ${text(unnamed)}`),
	};
	const env: ScriptEnv = {
		commands,
		macro: (name, arg) => (name === "char" ? "세라피나" : name === "getvar" ? (vars[arg ?? ""] ?? "") : undefined),
		unsupported: ["fetch"],
	};
	return { env, vars, log };
}

describe("슬래시 스크립트: 읽기", () => {
	it("맨 바깥의 |로만 나눈다 (따옴표로 시작한 인자·묶음·\\| 안은 그대로)", () => {
		const cmds = parseScript('/a "x|y" | /b {: /c | /d :} | /e \\| f');
		expect(cmds.map((c) => [c.name, c.unnamed])).toEqual([
			["a", "x|y"],
			["b", { kind: "closure", source: " /c | /d " }],
			["e", "| f"],
		]);
	});
	it("글 중간의 따옴표는 글자 — 짝이 안 맞아도 다음 |에서 끝난다", () => {
		const cmds = parseScript('/gen 그녀가 "안녕 이라고 했다 | /sendas name="{{char}}"');
		expect(cmds.map((c) => c.name)).toEqual(["gen", "sendas"]);
		expect(cmds[0].unnamed).toBe('그녀가 "안녕 이라고 했다');
		expect(cmds[1].named.name).toBe("{{char}}");
	});
	it("|| 는 파이프를 끊고, 주석(// /# /* */)과 /로 시작하지 않는 조각은 건너뛴다", () => {
		const cmds = parseScript("/a || /# 메모 | /* 블록\n주석 */ /b | 그냥 글 | /c");
		expect(cmds.map((c) => [c.name, !!c.breakPipe])).toEqual([
			["a", false],
			["b", true],
			["c", false],
		]);
	});
	it("/:세트.버튼 → /run, {: :}() 바로 실행 묶음, 목록 값", () => {
		expect(parseCommand('/:"지시.빠른 지시"')).toMatchObject({ name: "run", unnamed: "지시.빠른 지시" });
		expect(parseCommand("/:세트.버튼")).toMatchObject({ name: "run", unnamed: "세트.버튼" });
		expect(parseCommand("/echo {: /getvar hp :}()")?.unnamed).toEqual({ kind: "closure", source: " /getvar hp ", immediate: true });
		expect(parseCommand('/buttons labels=["예","아니오"] 고르세요')).toMatchObject({ named: { labels: '["예","아니오"]' }, unnamed: "고르세요" });
	});
	it("이름 있는 인자·따옴표·묶음·이름 없는 인자", () => {
		expect(parseCommand('/if left=a right="" rule=eq {: /abort :}')).toEqual({
			name: "if",
			named: { left: "a", right: "", rule: "eq" },
			unnamed: { kind: "closure", source: " /abort " },
		});
		expect(parseCommand('/echo color=blue "따옴표 글"')).toEqual({ name: "echo", named: { color: "blue" }, unnamed: "따옴표 글" });
		expect(parseCommand("/gen 프롬프트 내용 : x")?.unnamed).toBe("프롬프트 내용 : x");
		expect(parseCommand("/trigger")?.unnamed).toBeNull();
	});
	it("빈 커맨드(||)와 // 주석은 건너뛰고, 닫히지 않은 묶음은 오류", () => {
		expect(parseScript("/a || // 메모 | /b").map((c) => c.name)).toEqual(["a", "b"]);
		expect(() => parseScript("/if {: /a")).toThrow(ScriptError);
	});
});

// 사용자가 준 실제 SillyTavern QR 파일 (src-tauri/tests/sillyTavern/qr)
const QR_FILES = import.meta.glob("../../../src-tauri/tests/sillyTavern/qr/*.json", { eager: true, import: "default" }) as Record<string, { message: string }>;
const qr = (name: string) => QR_FILES[`../../../src-tauri/tests/sillyTavern/qr/${name}`].message;

// 실제 파일은 git에 넣지 않는다 (사용자 데이터) — 없으면(CI·새로 받은 저장소) 건너뜀
describe.skipIf(!Object.keys(QR_FILES).length)("실제 QR 파일 읽기", () => {
	it("분석: input → setvar → if(echo·abort) → gen → comment, gen 본문은 </System>까지", () => {
		const cmds = parseScript(qr("(분석)텍스트만.qr.json"));
		expect(cmds.map((c) => c.name)).toEqual(["input", "setvar", "if", "gen", "comment"]);
		expect(parseScript((cmds[2].unnamed as { source: string }).source).map((c) => c.name)).toEqual(["echo", "abort"]);
		expect(String(cmds[3].unnamed).endsWith("</System>")).toBe(true);
		expect(String(cmds[4].unnamed)).toContain("<details>");
		expect(cmds[3].breakPipe).toBe(true);
	});
	it("자동사냥: 본문 중간의 짝 안 맞는 따옴표에도 gen → sendas로 나뉜다", () => {
		const cmds = parseScript(qr("[생성] ❤️_🔥 자동사냥.qr.json"));
		expect(cmds.map((c) => c.name)).toEqual(["input", "setvar", "if", "gen", "sendas"]);
		expect(String(cmds[3].unnamed)).toContain("Omniscient third-person always");
		expect(cmds[4].named.name).toBe("{{char}}");
	});
	it("무물: 따옴표로 감싼 input 질문", () => {
		const cmds = parseScript(qr("무물🎤.qr.json"));
		expect(cmds.map((c) => c.name)).toEqual(["input", "gen", "sendas"]);
		expect(cmds[0].unnamed).toBe("Ask {{char}} anything");
	});
	it("뉴스: 이스케이프 안 된 | 뒤 조각은 건너뛴다 (SillyTavern과 같음)", () => {
		const cmds = parseScript(qr("📺뉴스.qr.json"));
		expect(cmds.map((c) => c.name)).toEqual(["setvar", "gen", "sendas", "flushvar"]);
		expect(cmds[0].named.key).toBe("news_instruction");
		expect(String(cmds[0].unnamed).endsWith("title: [Title]")).toBe(true);
		expect(cmds[2].named.name).toBe("{{groupNotMuted}}");
		expect(cmds[3].unnamed).toBe("news_instruction");
	});
});

describe("슬래시 스크립트: 실행", () => {
	it("사용자 예시: 입력이 있으면 AI 글을 캐릭터 말로 보낸다", async () => {
		const app = fakeApp("숲으로 가자");
		const r = await runScript(QUICK, app.env);
		expect(r.aborted).toBe(false);
		expect(app.vars.user_topic).toBe("숲으로 가자");
		expect(app.log).toEqual(["sendas(세라피나): AI가 쓴 글 [프롬프트 내용 : 숲으로 가자]"]);
	});
	it("사용자 예시: 입력이 비면 알리고 멈춘다 (AI를 부르지 않음)", async () => {
		const app = fakeApp("");
		const r = await runScript(QUICK, app.env);
		expect(r.aborted).toBe(true);
		expect(app.log).toEqual(["echo(blue): 생성을 취소하였습니다."]);
	});
	it("/if else=, 숫자 비교, 앞 결과 넘기기", async () => {
		const app = fakeApp("");
		app.vars.hp = "9";
		const r = await runScript('/getvar hp | /if left={{pipe}} right=10 rule=lt {: /echo "낮음" :} else={: /echo "높음" :}', app.env);
		expect(r.aborted).toBe(false);
		expect(app.log).toEqual(["echo(): 낮음"]);
		expect(compare("9", "10", "lt")).toBe(true);
		expect(compare("b", "abc", "in")).toBe(false);
		expect(compare("abc", "b", "in")).toBe(true);
	});
	it("모르는 커맨드·지원하지 않는 커맨드·단계 상한", async () => {
		const app = fakeApp("");
		await expect(runScript("/nope", app.env)).rejects.toThrow("/nope: 없는 명령어");
		await expect(runScript("/fetch https://example.com", app.env)).rejects.toThrow("쓸 수 없는");
		await expect(runScript("/echo a | /echo b | /echo c", { ...app.env, maxSteps: 2 })).rejects.toThrow("2번 넘게");
	});
});

describe("흐름·변수", () => {
	/** 가짜 앱 + 숫자 더하기 (/add 1 2 → 3) */
	const env = (extra: Partial<ScriptEnv> = {}) => {
		const app = fakeApp("");
		app.env.commands.add = ({ unnamed }) => String(String(unnamed).split(/\s+/).filter(Boolean).reduce((a, b) => a + Number(b), 0));
		return { app, env: { ...app.env, ...extra } };
	};
	it("/times와 {{timesIndex}}", async () => {
		const { app, env: e } = env();
		await runScript("/times 3 {: /echo 바퀴 {{timesIndex}} :}", e);
		expect(app.log).toEqual(["echo(): 바퀴 0", "echo(): 바퀴 1", "echo(): 바퀴 2"]);
	});
	it("/while은 조건을 바퀴마다 다시 본다 (left=변수 이름)", async () => {
		const { env: e } = env();
		const r = await runScript("/let i 0 | /while left=i right=3 rule=lt {: /add {{var::i}} 1 | /var key=i {{pipe}} :} | /var i", e);
		expect(r.pipe).toBe("3");
	});
	it("범위: 안쪽 /var는 바깥 변수를 바꾸고, 안쪽 /let은 밖에서 안 보인다", async () => {
		const { env: e } = env();
		expect((await runScript("/let x 1 | /run {: /var x 2 | /let y 5 :} | /var x", e)).pipe).toBe("2");
		expect((await runScript("/run {: /let y 5 :} | /var y", e)).pipe).toBe("");
	});
	it("/break는 반복을 그 값으로 끝내고, /return은 /run 묶음의 값", async () => {
		const { env: e } = env();
		expect((await runScript("/times 10 {: /if left={{timesIndex}} right=2 rule=eq {: /break 멈춤 :} :}", e)).pipe).toBe("멈춤");
		expect((await runScript("/let f {: a=1 /return {{var::a}}번 :} | /run f a=7", e)).pipe).toBe("7번");
		expect((await runScript("/let f {: a=1 /return {{arg::a}}번 :} | /:f", e)).pipe).toBe("1번");
	});
	it("{: :}() 바로 실행, 빠른 답장 부르기, 목록 index", async () => {
		const { app, env: e } = env({ quickReply: (n) => (n === "세트.버튼" ? "/echo 버튼이 불림" : undefined) });
		await runScript("/echo {: /return 안쪽 :}()", e);
		await runScript('/:"세트.버튼"', e);
		expect(app.log).toEqual(["echo(): 안쪽", "echo(): 버튼이 불림"]);
		expect((await runScript('/let list ["a","b"] | /var key=list index=1', e)).pipe).toBe("b");
		expect((await runScript('/let list ["a","b"] | /var key=list index=0 z | /var list', e)).pipe).toBe('["z","b"]');
		await expect(runScript("/run 없는것", e)).rejects.toThrow("찾을 수 없습니다");
	});
	it("반복 상한에 걸리면 오류로 멈춘다", async () => {
		const { env: e } = env({ maxLoop: 5 });
		await expect(runScript("/while left=1 right=1 {: /echo 또 :}", e)).rejects.toThrow("5번 넘게");
		await expect(runScript("/times 6 {: /echo 또 :}", e)).rejects.toThrow("5번 넘게");
	});
});

describe("도구: 수학·글자·매크로", () => {
	const env = () => fakeApp("").env;
	const pipe = async (src: string) => (await runScript(src, env())).pipe;
	it("수학: 여러 수·변수 이름·JSON 목록, 0으로 나누기는 오류", async () => {
		expect(await pipe("/add 1 2 3")).toBe("6");
		expect(await pipe("/let a 10 | /sub a 3 2")).toBe("5");
		expect(await pipe("/mul [2,3,4]")).toBe("24");
		expect(await pipe("/div 7 2 | /round")).toBe("4");
		expect(await pipe("/max 3 9 1")).toBe("9");
		expect(await pipe("/pow 2 10")).toBe("1024");
		expect(await pipe("/abs -5 | /sqrt")).toBe(String(Math.sqrt(5)));
		await expect(pipe("/div 1 0")).rejects.toThrow("0으로");
		await expect(pipe("/add 1 사과")).rejects.toThrow("숫자가 아닙니다");
	});
	it("/rand는 범위 안, round=floor면 정수", async () => {
		for (let i = 0; i < 20; i++) {
			const v = Number(await pipe("/rand from=1 to=6 round=floor"));
			expect(v >= 1 && v <= 6 && Number.isInteger(v)).toBe(true);
		}
	});
	it("글자: /len(글·목록), /trimend·/trimstart(온전한 문장까지)", async () => {
		expect(await pipe("/len 안녕하세요")).toBe("5");
		expect(await pipe('/len ["a","b","c"]')).toBe("3");
		expect(await pipe("/trimend 첫 문장이다. 두 번째 문장도 끝났다! 잘린 문")).toBe("첫 문장이다. 두 번째 문장도 끝났다!");
		expect(await pipe("/trimstart 잘린 앞. 온전한 문장이다.")).toBe("온전한 문장이다.");
	});
	it("매크로: random·pick·roll·noop·trim·날짜", async () => {
		expect(["가", "나", "다"]).toContain(await pipe("/return {{random::가::나::다}}"));
		expect(["가", "나"]).toContain(await pipe("/return {{pick::가::나}}"));
		expect(["사과", "배"]).toContain(await pipe("/return {{random:사과,배}}"));
		const d = Number(await pipe("/return {{roll::2d6}}"));
		expect(d >= 2 && d <= 12).toBe(true);
		expect(await pipe("/return 앞{{noop}}뒤")).toBe("앞뒤");
		expect(await pipe("/return 앞\n{{trim}}\n뒤")).toBe("앞뒤");
		expect(await pipe("/return {{isodate}}")).toMatch(/^\d{4}-\d{2}-\d{2}$/);
	});
});

describe("멈추기", () => {
	it("멈추면 다음 커맨드부터 돌지 않고, 반복 안에서도 다음 바퀴 전에 멈춘다", async () => {
		const app = fakeApp("");
		let stop = false;
		app.env.commands.mark = ({ unnamed }) => {
			app.log.push(`mark ${String(unnamed)}`);
			if (unnamed === "2") stop = true;
		};
		const r = await runScript("/mark 1 | /mark 2 | /mark 3", { ...app.env, stopped: () => stop });
		expect(r).toMatchObject({ aborted: true, stopped: true });
		expect(app.log).toEqual(["mark 1", "mark 2"]);

		app.log.length = 0;
		stop = false;
		const r2 = await runScript("/times 100 {: /mark {{timesIndex}} :}", { ...app.env, stopped: () => stop });
		expect(r2.stopped).toBe(true);
		expect(app.log).toEqual(["mark 0", "mark 1", "mark 2"]);
	});
});

describe("Rust 엔진과 같은 문법 (stscript_compat.json)", () => {
	const cases = JSON.parse(compat) as { code: string; pipe: string }[];
	it.each(cases)("$code → $pipe", async ({ code, pipe }) => {
		const { place } = fakePlace();
		const env = environment(place, { values: {}, taint: new Map(), audience: new Set() }, () => false);
		expect((await runScript(code, env)).pipe).toBe(pipe);
	});
});

describe("출처: 모델·변수에서 온 글", () => {
	/** `secret` came from a model; commands record what they were given and where it came from. */
	function tainted() {
		const seen: { name: string; text: string; taint: number }[] = [];
		const record = (name: string): Handler => ({ unnamed, taint }) => void seen.push({ name, text: String(unnamed), taint });
		const env: ScriptEnv = {
			commands: { send: record("send"), keep: record("keep"), gen: () => new Tainted("모델의 글", VAR_DATA) },
			macro: (name, arg) => (name === "getvar" && arg === "secret" ? new Tainted("42", VAR_DATA) : name === "getvar" && arg === "code" ? new Tainted("{: /keep run :}", VAR_DATA) : name === "lastmessage" ? new Tainted("/setvar key=x 1", LITERAL) : undefined),
			variable: name => (name === "secret" ? new Tainted("42", VAR_DATA) : undefined),
		};
		return { env, seen };
	}
	it("파이프·로컬 변수·글 잇기·클로저를 지나도 출처가 남는다", async () => {
		const { env, seen } = tainted();
		const r = await runScript("/gen 아무거나 | /let x {{pipe}} | /run {: /send 앞 {{var::x}} :}", env);
		expect(seen).toEqual([{ name: "send", text: "앞 모델의 글", taint: VAR_DATA }]);
		expect(r.pipeTaint & VAR_DATA).toBeTruthy();
	});
	it("env.variable로 몰래 읽은 값도 출처가 남는다 (/add secret 0)", async () => {
		const { env } = tainted();
		const r = await runScript("/add secret 0", env);
		expect(r).toMatchObject({ pipe: "42", pipeTaint: VAR_DATA });
		expect((await runScript("/mul secret 1 | /sub {{pipe}} 1", env)).pipeTaint).toBe(VAR_DATA);
	});
	it("모델·변수의 글은 명령으로 실행하지 않는다", async () => {
		const { env, seen } = tainted();
		await expect(runScript("/let f {{getvar::code}} | /run f", env)).rejects.toThrow(ScriptError);
		await expect(runScript("/times 2 {{getvar::code}}", env)).rejects.toThrow(ScriptError);
		expect(seen).toEqual([]);
	});
	it("사람이 쓴 글은 출처가 없다", async () => {
		const { env, seen } = tainted();
		const r = await runScript("/send 안녕 | /let x 1 | /keep {{var::x}}", env);
		expect(seen.map(s => s.taint)).toEqual([0, 0]);
		expect(r.pipeTaint).toBe(0);
	});
	it("이력에서 그대로 옮긴 글은 LITERAL이다", async () => {
		const { env, seen } = tainted();
		await runScript("/send {{lastmessage}}", env);
		expect(seen[0]).toMatchObject({ text: "/setvar key=x 1", taint: LITERAL });
	});
});
