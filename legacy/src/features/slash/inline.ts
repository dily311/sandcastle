import { runScript, getIndexed, type ArgValue, type Handler } from "./script";

// 화면을 다시 그려도 저장·삭제·AI 호출이 반복되지 않도록 메시지에선 순수 명령만 실행한다.
const allowed = new Set("echo pass return let var getvar setvar if add sub mul div mod pow max min abs sqrt round sin cos log len trimstart trimend".split(" "));
const str = (arg?: ArgValue) => typeof arg === "string" ? arg : "";
const markup = /(?:```[\s\S]*?(?:```|$)|`[^`\n]*`|<(script|style)\b[\s\S]*?(?:<\/\1\s*>|$))|<%[=-]?\s*(\/[\s\S]*?)\s*%>/gi;

/** 입력 전체가 한 스크립트인 경우에만 명시적인 슬래시 실행으로 처리한다. */
export function unwrapScript(text: string): string {
	const s = text.trim();
	if (!s.startsWith("<%") || s.indexOf("%>") !== s.length - 2) return text;
	const body = s.slice(2, -2).trim();
	return body.startsWith("/") ? body : text;
}

export interface InlineContext {
	char?: string;
	user?: string;
	variables?: Record<string, unknown>;
}

export async function renderInlineScripts(text: string, ctx: InlineContext = {}): Promise<string> {
	if (!text.includes("<%") || !text.includes("%>")) return text;
	let vars = new Map<string, string>();
	for (const [key, value] of Object.entries(ctx.variables ?? {})) {
		const v = typeof value === "string" ? value : JSON.stringify(value);
		if (v !== undefined && v.length <= 8192) vars.set(key, v);
	}
	const commands: Record<string, Handler> = {
		echo: ({ unnamed }) => str(unnamed),
		pass: ({ unnamed }) => str(unnamed),
		getvar: ({ named, unnamed }) => {
			const v = vars.get(str(named.key) || str(unnamed)) ?? "";
			return named.index === undefined ? v : getIndexed(v, str(named.index)) ?? "";
		},
		setvar: ({ named, unnamed }) => {
			if (!str(named.key)) throw new Error("Missing key");
			vars.set(str(named.key), str(unnamed));
			return "";
		},
	};
	let output = "", offset = 0, remaining = 32;
	for (const match of text.matchAll(markup)) {
		const source = match[2];
		if (!source || source.length > 4096 || text[match.index - 1] === "\\") continue;
		if (--remaining < 0) break;
		const before = text.slice(0, match.index);
		// 대화 변수가 외부 미디어 주소나 HTML 속성으로 들어가지 않게 한다.
		if (before.lastIndexOf("<") > before.lastIndexOf(">")) continue;
		if (before.lastIndexOf("](") > before.lastIndexOf(")") || /https?:\/\/[^\s<>]*$/i.test(before)) continue;
		const original = new Map(vars);
		try {
			const result = await runScript(source, {
				commands, maxSteps: 48, maxLoop: 1, maxExpansion: 8192,
				trace(name) { if (!allowed.has(name)) throw new Error("Unsupported inline command"); },
				variable: (key) => vars.get(key),
				macro: (name, arg) => {
					if (name === "char") return ctx.char;
					if (name === "user") return ctx.user;
					if (name === "getvar") return vars.get(arg?.trim() ?? "") ?? "";
				},
			});
			if (result.pipe.length > 8192) throw new Error("Output limit");
			output += text.slice(offset, match.index) + result.pipe.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll("[", "&#91;").replaceAll("]", "&#93;");
			offset = match.index + match[0].length;
		} catch {
			// 지원하지 않는 명령은 원문을 남긴다.
			vars = original;
		}
	}
	return output + text.slice(offset);
}
