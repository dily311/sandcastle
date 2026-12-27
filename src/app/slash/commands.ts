import type { AppState } from "$/app/state.svelte";
import type { Timeline } from "$/pages/story/timeline.svelte";
import { scriptOf } from "$/pages/library/writings";
import { t, type TextKey } from "$/i18n/index.svelte";
import { showError, showInfo } from "$/ui/notices.svelte";
import { ask } from "$/ui/asking.svelte";
import { abortScript, addTo, getIndexed, roll, runScript, ScriptError, setIndexed, type ArgValue, type Handler, type ScriptEnv } from "./script";

/** Where commands run: the scene of a story, or a room on its phone. */
export interface Place {
	app: AppState;
	storyId: string;
	channel: string;
	timeline: Timeline;
	/** What is typed. */
	input: { get: () => string; set: (text: string) => void };
}
/** One run may call the AI this often, so that a loop cannot spend without end. */
export const AI_LIMIT = 5;
const GLOBALS = "sandcastle.slash.globals";
/** Known to SillyTavern, without a counterpart here. */
const UNSUPPORTED = ["import", "fetch", "js", "api", "bg", "theme", "css", "member-add", "member-remove", "member-get", "member-count", "group", "sd", "imagine", "inject", "listinjects", "flushinject", "hide", "unhide", "comment"];
/** Shown while a command is typed. The rest of STscript works as well. */
export const listed = ["send", "sys", "sendas", "trigger", "continue", "regen", "impersonate", "gen", "genraw", "chapter", "branch", "bookmark", "time", "search", "del", "persona", "preset", "model", "setvar", "getvar", "roll", "echo"] as const;
/** Commands of the scene. A phone room has neither chapters nor swipes to speak of. */
const ofScene = new Set<string>(["chapter", "branch", "bookmark"]);
export const suggest = (typed: string, channel: string) => {
	const start = /^\/([a-z-]*)$/i.exec(typed)?.[1].toLowerCase();
	return start === undefined ? [] : listed.filter(name => name.startsWith(start) && (channel === "scene" || !ofScene.has(name))).map(name => ({ name, about: t(`slash.do.${name}` as TextKey) }));
};
export const isSlash = (text: string) => /^\/(?:[a-z]|:)/i.test(text.trimStart());

const text = (v: ArgValue | undefined) => (typeof v === "string" ? v : "");
const fail = (key: string, values: Record<string, string> = {}) => new ScriptError(t(`slash.${key}` as TextKey, values));

/** "3", "2-5", "-1", or nothing for the last one, as positions from 0. */
function positions(arg: string, count: number): number[] {
	const said = arg.trim();
	if (!said) return count ? [count - 1] : [];
	const m = /^(-?\d+)(?:\s*-\s*(\d+))?$/.exec(said);
	if (!m) return [];
	const fix = (n: number) => (n < 0 ? count + n : n);
	const [a, b] = [fix(Number(m[1])), fix(Number(m[2] ?? m[1]))];
	return Array.from({ length: Math.max(0, Math.min(count - 1, b) - Math.max(0, a) + 1) }, (_, i) => Math.max(0, a) + i);
}
/** "+2h", "-30m", "+1d", or a time of the same day. */
export function shifted(now: number, said: string): number | null {
	const by = /^([+-]\d+)\s*([mhdw])$/i.exec(said.trim());
	if (by) return now + Number(by[1]) * { m: 60_000, h: 3_600_000, d: 86_400_000, w: 604_800_000 }[by[2].toLowerCase() as "m"]!;
	const at = /^(\d{1,2}):(\d{2})$/.exec(said.trim());
	return at && Number(at[1]) < 24 && Number(at[2]) < 60 ? new Date(now).setHours(Number(at[1]), Number(at[2]), 0, 0) : null;
}
export interface QuickButton {
	label: string;
	message: string;
	send: boolean;
}
export function quickSetOf(dataJson: string): { entries: { label: string; message: string; title: string }[]; autoSend: boolean } {
	try {
		const { entries, qrList, quickReplies, autoSend } = JSON.parse(dataJson);
		const list = [entries, qrList, quickReplies].find(Array.isArray) ?? [];
		return { entries: list.map((e: Record<string, unknown>) => ({ label: String(e?.label ?? ""), message: String(e?.message ?? ""), title: String(e?.title ?? "") })), autoSend: autoSend === true };
	} catch {
		return { entries: [], autoSend: false };
	}
}
/** The sets that are on here: everywhere, for someone in the cast, or for this story. */
const inPlay = (app: AppState, storyId: string, kind: "quick_reply" | "user_script") =>
	app.library
		.all(kind)
		.filter(set => set.enabled && (set.scope === "global" || (set.scope === "story" ? set.scopeId === storyId : app.castOf(storyId).includes(set.scopeId ?? ""))))
		.toSorted((a, b) => a.sortOrder - b.sortOrder);
export const quickSets = (app: AppState, storyId: string) => inPlay(app, storyId, "quick_reply");
export const userScripts = (app: AppState, storyId: string) => inPlay(app, storyId, "user_script").flatMap(item => {
	const { code } = scriptOf(item);
	return code.trim() ? [{ name: item.name, code }] : [];
});
export const quickButtons = (app: AppState, storyId: string): QuickButton[] =>
	quickSets(app, storyId).flatMap(set => {
		const { entries, autoSend } = quickSetOf(set.dataJson);
		return entries.filter(e => e.message.trim()).map(e => ({ label: e.label.trim() || e.message.slice(0, 16), message: e.message, send: autoSend }));
	});

type Store = Record<string, string>;
const readGlobals = (): Store => {
	try {
		return JSON.parse(localStorage.getItem(GLOBALS) ?? "{}");
	} catch {
		return {};
	}
};

export function environment(place: Place, vars: Store, stopped: () => boolean): ScriptEnv & { changed: Set<string> } {
	const { app, storyId, channel, timeline, input } = place;
	const { commands } = app;
	const story = () => app.story(storyId)!;
	const cast = () => app.castOf(storyId).flatMap(id => app.person(id) ?? []);
	const persona = () => app.person(story().personaId);
	const others = () => (channel === "scene" ? cast() : timeline.others.flatMap(id => app.person(id) ?? []));
	const audienceIds = () => [...new Set([story().personaId, ...others().map(p => p.id)].filter(id => id !== null))];
	const globals = readGlobals();
	const changed = new Set<string>();
	let calls = 0;
	const paid = (name: string) => {
		if (!app.generation(storyId)) throw fail("errNoProvider", { name });
		if (++calls > AI_LIMIT) throw fail("errAiLimit", { limit: String(AI_LIMIT), name });
	};
	/** Until the reply is there, so that what comes next can use it. */
	async function settled() {
		while (timeline.writing) {
			if (stopped()) return void timeline.stop();
			await new Promise(next => setTimeout(next, 100));
		}
	}
	async function add(name: string, kind: "user" | "assistant", actorId: string | null, body: string) {
		if (!body.trim()) throw fail("errEmpty", { name });
		await commands.storyAppendEventV1({ storyId, channel, kind, actorId, audienceIds: audienceIds(), body });
		app.touch();
		await timeline.refresh();
		return body;
	}
	async function write(name: string, request: string, withStory: boolean, system: string | null) {
		if (!request.trim()) throw fail("errEmpty", { name });
		paid(name);
		const { profile, model } = app.generation(storyId)!;
		return commands.asideGenerateV1({ storyId, channel, request, system, withStory, profileId: profile.id, modelOverride: model });
	}
	const named = (name: string, who: string, list = [...others(), persona()].filter(p => p !== undefined)) => {
		const found = list.find(p => p.name.toLocaleLowerCase() === who.trim().toLocaleLowerCase());
		if (!found) throw fail("errWho", { name, who });
		return found;
	};
	const scene = (name: string) => {
		if (channel !== "scene") throw fail("errOnlyStory", { name });
	};
	const variables = (store: Store, touch: (key: string) => void, prefix: "" | "global"): Record<string, Handler> => {
		const keyOf = (call: { named: Record<string, ArgValue>; unnamed: ArgValue }) => (text(call.named.key) || text(call.unnamed)).trim();
		const set = (name: string, key: string, value: string, index?: ArgValue) => {
			if (!key) throw fail("errKey", { name });
			store[key] = index === undefined ? value : setIndexed(store[key] ?? "", text(index), value);
			touch(key);
			return store[key];
		};
		const step = (name: string, key: string, by: number) => set(name, key, String((Number(store[key] ?? 0) || 0) + by));
		return {
			[`set${prefix}var`]: ({ named, unnamed }) => set(`set${prefix}var`, text(named.key).trim(), text(unnamed), named.index),
			[`get${prefix}var`]: call => {
				const value = store[keyOf(call)] ?? "";
				return call.named.index === undefined ? value : (getIndexed(value, text(call.named.index)) ?? "");
			},
			[`add${prefix}var`]: ({ named, unnamed }) => {
				const key = text(named.key).trim();
				return set(`add${prefix}var`, key, addTo(store[key] ?? "", text(unnamed)));
			},
			[`inc${prefix}var`]: call => step(`inc${prefix}var`, keyOf(call), 1),
			[`dec${prefix}var`]: call => step(`dec${prefix}var`, keyOf(call), -1),
			[`flush${prefix}var`]: call => void set(`flush${prefix}var`, keyOf(call), ""),
		};
	};
	const events = () => timeline.events;
	const lines = (list: number[], names: boolean) => list.map(i => events()[i]).map(e => (names && e.actorName ? `${e.actorName}: ${e.body}` : e.body)).join("\n\n");
	const setEnabled = async (name: string, on: boolean) => {
		const set = app.library.all("quick_reply").find(s => s.name === name.trim());
		if (!set) throw fail("errRunTargetNotFound", { name });
		await app.library.save(set, { enabled: on });
	};
	const narrate: Handler = ({ unnamed }) => add("sys", "assistant", null, text(unnamed));
	const table: Record<string, Handler> = {
		send: ({ unnamed }) => add("send", "user", story().personaId, text(unnamed)),
		sys: narrate,
		narrator: narrate,
		sendas: ({ named: given, unnamed }) => add("sendas", "assistant", (text(given.name) ? named("sendas", text(given.name)) : others()[0])?.id ?? null, text(unnamed)),
		trigger: async () => {
			paid("trigger");
			await timeline.send("", null);
			await settled();
			return timeline.lastReply?.body ?? "";
		},
		continue: async () => {
			paid("continue");
			await timeline.act("continue");
			await settled();
		},
		regen: async () => {
			paid("regen");
			await timeline.act("regenerate");
			await settled();
		},
		impersonate: async ({ unnamed }) => {
			paid("impersonate");
			await timeline.act("ghostwrite", text(unnamed));
			await settled();
			return input.get();
		},
		gen: ({ unnamed }) => write("gen", text(unnamed), true, null),
		genraw: ({ named, unnamed }) => write("genraw", text(unnamed), false, text(named.system) || null),
		messages: ({ named, unnamed }) => lines(positions(text(unnamed), events().length), !["off", "false", "0"].includes(text(named.names).toLowerCase())),
		cut: async ({ unnamed }) => {
			const list = positions(text(unnamed), events().length);
			const said = lines(list, false);
			await timeline.remove(list.map(i => events()[i].seq));
			return said;
		},
		del: async ({ unnamed }) => {
			await timeline.remove(events().slice(-Math.max(1, Number(text(unnamed)) || 1)).map(e => e.seq));
		},
		setinput: ({ unnamed }) => input.set(text(unnamed)),
		persona: async ({ unnamed }) => {
			const who = text(unnamed).trim();
			if (!who) return persona()?.name ?? "";
			const found = named("persona", who, app.people.filter(p => p.kind === "persona"));
			await app.setPersona(storyId, found.id);
			return found.name;
		},
		preset: async ({ unnamed }) => {
			const name = text(unnamed).trim();
			if (!name) return app.library.get(app.library.binding(storyId)?.presetId)?.name ?? "";
			const found = app.library.all("preset").find(p => p.name === name);
			if (!found) throw fail("errRunTargetNotFound", { name });
			await app.library.bind(storyId, { presetId: found.id });
			return found.name;
		},
		model: async ({ unnamed }) => {
			const now = app.generation(storyId);
			const model = text(unnamed).trim();
			if (model && now) await app.setGeneration(storyId, now.profile.id, model);
			return model || (now?.model ?? "");
		},
		chapter: async ({ unnamed }) => {
			scene("chapter");
			const title = text(unnamed).trim();
			if (!title) throw fail("errEmpty", { name: "chapter" });
			await commands.chapterSplitV1({ storyId, afterSeq: events().at(-1)?.seq ?? "0", title, audienceIds: audienceIds() });
			app.touch();
		},
		branch: async ({ unnamed }) => {
			scene("branch");
			await app.split(storyId, "branch", { title: text(unnamed) });
		},
		bookmark: async () => {
			scene("bookmark");
			const [reader, last] = [app.readerOf(storyId), events().at(-1)];
			if (reader && last) await app.marks.add(storyId, reader, last);
		},
		time: async ({ unnamed }) => {
			const now = Number(story().clock.effectiveClockAtMs);
			const next = shifted(now, text(unnamed));
			if (text(unnamed).trim() && next === null) throw fail("errNotANumber", { name: "time", value: text(unnamed) });
			if (next !== null) await app.setClock(storyId, { clockAtMs: String(next), driver: story().clock.driver });
			return new Date(next ?? now).toLocaleString();
		},
		search: () => app.search(storyId),
		roll: ({ unnamed }) => {
			const sum = roll(text(unnamed).trim() || "1d6");
			if (sum === null) throw fail("errNotANumber", { name: "roll", value: text(unnamed) });
			return String(sum);
		},
		"qr-set-on": ({ unnamed }) => setEnabled(text(unnamed), true),
		"qr-set-off": ({ unnamed }) => setEnabled(text(unnamed), false),
		"qr-chat-set-on": ({ unnamed }) => setEnabled(text(unnamed), true),
		"qr-chat-set-off": ({ unnamed }) => setEnabled(text(unnamed), false),
		echo: ({ named, unnamed }) => showInfo([text(named.title), text(unnamed)].filter(Boolean).join(" · ")),
		input: async ({ named, unnamed }) => (await ask({ kind: "text", title: text(unnamed) || t("slash.ask"), value: text(named.default), placeholder: text(named.placeholder), yes: text(named.okbutton ?? named.okButton) || undefined })) ?? abortScript(),
		popup: async ({ named, unnamed }) => ((await ask({ kind: "confirm", title: text(named.title) || t("slash.done"), body: text(unnamed), yes: text(named.okButton) || undefined, no: text(named.cancelButton) || undefined })) === null ? "0" : "1"),
		buttons: async ({ named, unnamed }) => {
			let choices: string[] = [];
			try {
				const list = JSON.parse(text(named.labels)) as unknown;
				choices = Array.isArray(list) ? list.map(String) : [];
			} catch {
				choices = text(named.labels).split(",").map(x => x.trim()).filter(Boolean);
			}
			if (!choices.length) throw fail("errLabels");
			return (await ask({ kind: "choose", title: text(unnamed) || t("slash.pick"), choices, multiple: ["true", "on", "1"].includes(text(named.multiple).toLowerCase()) })) ?? "";
		},
		...variables(vars, key => void changed.add(key), ""),
		...variables(globals, () => localStorage.setItem(GLOBALS, JSON.stringify(globals)), "global"),
	};
	const macros: Record<string, (arg?: string) => string> = {
		char: () => others()[0]?.name ?? "",
		charifnotgroup: () => others()[0]?.name ?? "",
		group: () => others().map(p => p.name).join(", "),
		groupnotmuted: () => others().map(p => p.name).join(", "),
		user: () => persona()?.name ?? "",
		getvar: arg => vars[(arg ?? "").trim()] ?? "",
		getglobalvar: arg => globals[(arg ?? "").trim()] ?? "",
		input: () => input.get(),
		newline: () => "\n",
		lastmessage: () => events().at(-1)?.body ?? "",
		lastmessageid: () => String(Math.max(0, events().length - 1)),
		lastcharmessage: () => events().findLast(e => !timeline.mine(e))?.body ?? "",
		lastusermessage: () => events().findLast(e => timeline.mine(e))?.body ?? "",
	};
	return {
		commands: table,
		unsupported: UNSUPPORTED,
		stopped,
		changed,
		variable: name => vars[name] ?? globals[name],
		macro: (name, arg) => macros[name]?.(arg),
		quickReply: name => {
			for (let i = name.indexOf("."); i > 0; i = name.indexOf(".", i + 1)) {
				const set = app.library.all("quick_reply").find(s => s.name === name.slice(0, i).trim());
				const entry = set && quickSetOf(set.dataJson).entries.find(e => e.label === name.slice(i + 1).trim());
				if (entry) return entry.message;
			}
		},
	};
}
/** Commands whose result is what the person asked to see, when nothing uses it. */
const shows = new Set(["getvar", "getglobalvar", "roll", "time", "model", "preset", "persona", "messages", "len", "rand", "add", "sub", "mul", "div", "mod", "pow", "max", "min", "abs", "sqrt", "round"]);

export async function runSlash(source: string, place: Place, stopped: () => boolean): Promise<void> {
	const { app, storyId } = place;
	let last = "";
	try {
		const saved = await app.commands.storyVariablesV1(storyId, null, null);
		const vars: Store = Object.fromEntries(saved.variables.map(v => [v.key, plainValue(v.valueJson)]));
		const env = environment(place, vars, stopped);
		env.trace = name => (last = name);
		try {
			const { pipe, stopped: cut } = await runScript(source, env);
			if (cut) showInfo(t("slash.stopped"));
			else if ((last === "gen" || last === "genraw") && pipe) place.input.set(pipe);
			else if (shows.has(last)) showInfo(pipe || "—");
		} finally {
			// What was changed before a failure stays changed.
			if (env.changed.size) {
				await app.commands.storyVariablesSetV1(storyId, [...env.changed].map(key => ({ key, valueJson: jsonOf(vars[key]) })), null, null, null, null);
				app.touch();
			}
		}
	} catch (error) {
		showError(t("slash.failed"), error instanceof ScriptError ? error.message : error);
	}
}
const plainValue = (json: string): string => {
	try {
		const value = JSON.parse(json);
		return typeof value === "string" ? value : JSON.stringify(value);
	} catch {
		return json;
	}
};
const jsonOf = (value: string): string => (/^-?\d+(?:\.\d+)?$/.test(value) ? value : JSON.stringify(value));
