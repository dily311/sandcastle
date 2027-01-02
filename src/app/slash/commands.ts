import type { AppState } from "$/app/state.svelte";
import type { Timeline } from "$/pages/story/timeline.svelte";
import { scriptOf } from "$/pages/library/writings";
import { t, type TextKey } from "$/i18n/index.svelte";
import { showError, showInfo } from "$/ui/notices.svelte";
import { ask } from "$/ui/asking.svelte";
import type { IconName } from "$/ui/icons";
import { parse } from "$/app/people";
import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
import { namespacedKey } from "$/lib/storageNamespace";
import { abortScript, addTo, getIndexed, LITERAL, roll, runScript, ScriptError, setIndexed, stopScript, Tainted, VAR_DATA, type ArgValue, type Handler, type ScriptEnv, type Taint } from "./script";

/** Where commands run: the scene of a story, or a room on its phone. */
export interface Place {
	app: AppState;
	storyId: string;
	channel: string;
	timeline: Timeline;
	/** Where what is typed in this place is kept. */
	field: () => string;
}
/** One run may call the AI this often, so that a loop cannot spend without end. */
export const AI_LIMIT = 5;
const GLOBALS = "sandcastle.slash.globals";
/** Globals last written from words of a model or a variable. They stay so when read again in another run. */
const GLOBALS_TAINTED = "sandcastle.slash.globalsTainted";
/** Known to SillyTavern, without a counterpart here. */
const UNSUPPORTED = ["import", "fetch", "js", "api", "bg", "theme", "css", "member-add", "member-remove", "member-get", "member-count", "group", "sd", "imagine", "inject", "listinjects", "flushinject", "hide", "unhide", "comment"];
/** Shown while a command is typed. The rest of STscript works as well. */
export const listed = {
	agent: "ask",
	send: "send",
	sys: "book",
	sendas: "userPlus",
	trigger: "chat",
	continue: "next",
	regen: "refresh",
	impersonate: "edit",
	gen: "model",
	genraw: "plan",
	chapter: "list",
	branch: "branch",
	bookmark: "bookmark",
	time: "clock",
	search: "search",
	del: "trash",
	persona: "person",
	preset: "manage",
	model: "cloud",
	setvar: "variable",
	getvar: "eye",
	roll: "target",
	echo: "bell",
} as const satisfies Record<string, IconName>;
/** Commands of the scene. A phone room has neither chapters nor swipes to speak of. */
const ofScene = new Set<string>(["agent", "chapter", "branch", "bookmark"]);
export const suggest = (typed: string, channel: string) => {
	const start = /^\/([a-z-]*)$/i.exec(typed)?.[1].toLowerCase();
	return start === undefined ? [] : (Object.keys(listed) as (keyof typeof listed)[]).filter(name => name.startsWith(start) && (channel === "scene" || !ofScene.has(name))).map(name => ({ name, icon: listed[name], about: t(`slash.do.${name}` as TextKey) }));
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
		return JSON.parse(localStorage.getItem(namespacedKey(GLOBALS)) ?? "{}");
	} catch {
		return {};
	}
};
const readTaintedGlobals = (): Set<string> => {
	try {
		const list = JSON.parse(localStorage.getItem(namespacedKey(GLOBALS_TAINTED)) ?? "[]") as unknown;
		return new Set(Array.isArray(list) ? list.map(String) : []);
	} catch {
		return new Set();
	}
};

/** The story's variables as this room knows them. */
export interface Vars {
	values: Store;
	/** Keys whose value a model or a script wrote. */
	taint: Map<string, Taint>;
	/** Keys only the people of one room may know. */
	audience: Set<string>;
}
/** Where a message came from: words taken over as they were, or words a model wrote. */
function eventTaint(event: StoryEvent): Taint {
	const meta = parse(event.metaJson);
	if (meta.literalDraft === true || meta.scriptNarrate === true) return LITERAL;
	return event.kind === "user" ? 0 : VAR_DATA;
}

export function environment(place: Place, vars: Vars, stopped: () => boolean): ScriptEnv & { changed: Set<string>; session: { private: boolean }; setInput: (text: string, taint: Taint) => void } {
	const { app, storyId, channel, timeline, field } = place;
	const { commands } = app;
	const story = () => app.story(storyId)!;
	const cast = () => app.castOf(storyId).flatMap(id => app.person(id) ?? []);
	const persona = () => app.person(story().personaId);
	const others = () => (channel === "scene" ? cast() : timeline.others.flatMap(id => app.person(id) ?? []));
	const audienceIds = () => [...new Set([story().personaId, ...others().map(p => p.id)].filter(id => id !== null))];
	const globals = readGlobals();
	const taintedGlobals = readTaintedGlobals();
	const changed = new Set<string>();
	/** A run in a room of a few people knows what only they know, from its first step. */
	const session = { private: channel !== "scene" };
	const latch = () => void (session.private = true);
	let calls = 0;
	const paid = (name: string) => {
		if (!app.generation(storyId)) throw fail("errNoProvider", { name });
		if (++calls > AI_LIMIT) throw fail("errAiLimit", { limit: String(AI_LIMIT), name });
	};
	/** Nothing goes out once who may see what changed since the run began. */
	const live = () => {
		if (stopped()) stopScript();
	};
	/** Settings and places that others share are out of reach once the run read something private. */
	const shared = (name: string) => {
		if (session.private) throw fail("errPrivate", { name });
	};
	const kept = (name: string, taint: Taint) => {
		if (taint & LITERAL) throw fail("errLiteral", { name });
	};
	/** Until the reply is there, so that what comes next can use it. */
	async function settled() {
		while (timeline.writing) {
			if (stopped()) return void timeline.stop();
			await new Promise(next => setTimeout(next, 100));
		}
	}
	/** Words from a model or a variable are written down as they are, never read as commands or settings. */
	async function add(name: string, kind: "user" | "assistant", actorId: string | null, body: string, taint: Taint) {
		if (!body.trim()) throw fail("errEmpty", { name });
		live();
		if (taint) await commands.sendUserMessageV1({ storyId, channel, kind, actorId, audienceIds: audienceIds(), body, literalDraft: true, ...app.sealed() });
		else await commands.storyAppendEventV1({ storyId, channel, kind, actorId, audienceIds: audienceIds(), body, ...app.fence() });
		app.touch();
		await timeline.refresh();
		return new Tainted(body, taint);
	}
	async function write(name: string, request: string, withStory: boolean, system: string | null) {
		if (!request.trim()) throw fail("errEmpty", { name });
		paid(name);
		live();
		const { profile, model } = app.generation(storyId)!;
		const text = await commands.asideGenerateV1({ storyId, channel, request, system, withStory, profileId: profile.id, modelOverride: model, requestId: crypto.randomUUID(), ...app.fence() });
		return new Tainted(text, VAR_DATA);
	}
	/** Puts words into the field. What a model or a variable wrote stays only words there; what a private run read stays in its room. */
	function setInput(text: string, taint: Taint) {
		live();
		app.unsent.write(field(), text, { literalDraft: taint !== 0, privateDraft: session.private, privateSourceChannel: session.private ? channel : null });
	}
	const named = (name: string, who: string, list = [...others(), persona()].filter(p => p !== undefined)) => {
		const found = list.find(p => p.name.toLocaleLowerCase() === who.trim().toLocaleLowerCase());
		if (!found) throw fail("errWho", { name, who });
		return found;
	};
	const scene = (name: string) => {
		if (channel !== "scene") throw fail("errOnlyStory", { name });
	};
	const readStory = (key: string) => {
		if (vars.audience.has(key)) latch();
		return new Tainted(vars.values[key] ?? "", vars.taint.get(key) ?? 0);
	};
	const readGlobal = (key: string) => new Tainted(globals[key] ?? "", taintedGlobals.has(key) ? VAR_DATA : 0);
	const keepGlobals = () => {
		localStorage.setItem(namespacedKey(GLOBALS), JSON.stringify(globals));
		localStorage.setItem(namespacedKey(GLOBALS_TAINTED), JSON.stringify([...taintedGlobals]));
	};
	interface Kind {
		prefix: "" | "global";
		read: (key: string) => Tainted;
		/** Checks that the value may be kept there, then keeps it. */
		put: (name: string, key: string, value: string, taint: Taint) => void;
	}
	const storyVars: Kind = {
		prefix: "",
		read: readStory,
		put(name, key, value, taint) {
			kept(name, taint);
			vars.values[key] = value;
			if (taint) vars.taint.set(key, VAR_DATA);
			else vars.taint.delete(key);
			changed.add(key);
		},
	};
	const globalVars: Kind = {
		prefix: "global",
		read: readGlobal,
		put(name, key, value, taint) {
			shared(name);
			kept(name, taint);
			globals[key] = value;
			if (taint) taintedGlobals.add(key);
			else taintedGlobals.delete(key);
			keepGlobals();
		},
	};
	const variables = ({ prefix, read, put }: Kind): Record<string, Handler> => {
		const keyOf = (call: { named: Record<string, ArgValue>; unnamed: ArgValue }) => (text(call.named.key) || text(call.unnamed)).trim();
		const set = (name: string, key: string, value: string, taint: Taint, index?: ArgValue) => {
			if (!key) throw fail("errKey", { name });
			const before = read(key);
			put(name, key, index === undefined ? value : setIndexed(before.text, text(index), value), index === undefined ? taint : taint | before.taint);
			return read(key);
		};
		const step = (name: string, key: string, by: number) => {
			const before = read(key);
			return set(name, key, String((Number(before.text || 0) || 0) + by), before.taint);
		};
		return {
			[`set${prefix}var`]: ({ named, unnamed, taint }) => set(`set${prefix}var`, text(named.key).trim(), text(unnamed), taint, named.index),
			[`get${prefix}var`]: call => {
				const value = read(keyOf(call));
				return call.named.index === undefined ? value : new Tainted(getIndexed(value.text, text(call.named.index)) ?? "", value.taint);
			},
			[`add${prefix}var`]: ({ named, unnamed, taint }) => {
				const key = text(named.key).trim();
				const before = read(key);
				return set(`add${prefix}var`, key, addTo(before.text, text(unnamed)), taint | before.taint);
			},
			[`inc${prefix}var`]: call => step(`inc${prefix}var`, keyOf(call), 1),
			[`dec${prefix}var`]: call => step(`dec${prefix}var`, keyOf(call), -1),
			[`flush${prefix}var`]: call => void set(`flush${prefix}var`, keyOf(call), "", 0),
		};
	};
	/** What happened in this room only. The scene never reads phone messages shown beside it. */
	const events = () => timeline.events.filter(e => e.channel === channel);
	const lines = (list: number[], names: boolean) => {
		const picked = list.map(i => events()[i]);
		return new Tainted(picked.map(e => (names && e.actorName ? `${e.actorName}: ${e.body}` : e.body)).join("\n\n"), picked.reduce((all, e) => all | eventTaint(e), 0));
	};
	const said = (event: StoryEvent | undefined) => new Tainted(event?.body ?? "", event ? eventTaint(event) : 0);
	const setEnabled = async (name: string, on: boolean) => {
		shared(on ? "qr-on" : "qr-off");
		const set = app.library.all("quick_reply").find(s => s.name === name.trim());
		if (!set) throw fail("errRunTargetNotFound", { name });
		await app.library.save(set, { enabled: on });
	};
	const narrate: Handler = ({ unnamed, taint }) => add("sys", "assistant", null, text(unnamed), taint);
	const table: Record<string, Handler> = {
		send: ({ unnamed, taint }) => add("send", "user", story().personaId, text(unnamed), taint),
		sys: narrate,
		narrator: narrate,
		sendas: ({ named: given, unnamed, taint }) => add("sendas", "assistant", (text(given.name) ? named("sendas", text(given.name)) : others()[0])?.id ?? null, text(unnamed), taint),
		trigger: async () => {
			paid("trigger");
			live();
			await timeline.send("", null);
			await settled();
			const reply = said(timeline.lastReply ?? undefined);
			return new Tainted(reply.text, reply.taint | VAR_DATA);
		},
		continue: async () => {
			paid("continue");
			live();
			await timeline.act("continue");
			await settled();
		},
		regen: async () => {
			paid("regen");
			live();
			await timeline.act("regenerate");
			await settled();
		},
		impersonate: async ({ unnamed }) => {
			paid("impersonate");
			live();
			await timeline.act("ghostwrite", text(unnamed));
			await settled();
			return new Tainted(app.unsent.get(field()), VAR_DATA);
		},
		gen: ({ unnamed }) => write("gen", text(unnamed), true, null),
		genraw: ({ named, unnamed }) => write("genraw", text(unnamed), false, text(named.system) || null),
		messages: ({ named, unnamed }) => lines(positions(text(unnamed), events().length), !["off", "false", "0"].includes(text(named.names).toLowerCase())),
		cut: async ({ unnamed }) => {
			const list = positions(text(unnamed), events().length);
			const taken = lines(list, false);
			live();
			await timeline.remove(list.map(i => events()[i].seq));
			return taken;
		},
		del: async ({ unnamed }) => {
			live();
			await timeline.remove(events().slice(-Math.max(1, Number(text(unnamed)) || 1)).map(e => e.seq));
		},
		setinput: ({ unnamed, taint }) => setInput(text(unnamed), taint),
		persona: async ({ unnamed }) => {
			const who = text(unnamed).trim();
			if (!who) return persona()?.name ?? "";
			shared("persona");
			const found = named("persona", who, app.people.filter(p => p.kind === "persona"));
			live();
			await app.setPersona(storyId, found.id);
			// Another persona knows other things. Nothing of this run goes on under them.
			stopScript();
		},
		preset: async ({ unnamed, taint }) => {
			const name = text(unnamed).trim();
			if (!name) return app.library.get(app.library.binding(storyId)?.presetId)?.name ?? "";
			shared("preset");
			if (taint) throw fail("errTainted", { name: "preset" });
			const found = app.library.all("preset").find(p => p.name === name);
			if (!found) throw fail("errRunTargetNotFound", { name });
			live();
			await app.library.bind(storyId, { presetId: found.id });
			return found.name;
		},
		model: async ({ unnamed, taint }) => {
			const now = app.generation(storyId);
			const model = text(unnamed).trim();
			if (model) {
				shared("model");
				if (taint) throw fail("errTainted", { name: "model" });
			}
			live();
			if (model && now) await app.setGeneration(storyId, now.profile.id, model);
			return model || (now?.model ?? "");
		},
		chapter: async ({ unnamed }) => {
			scene("chapter");
			const title = text(unnamed).trim();
			if (!title) throw fail("errEmpty", { name: "chapter" });
			live();
			await commands.chapterSplitV1({ storyId, afterSeq: events().at(-1)?.seq ?? "0", title, audienceIds: audienceIds(), ...app.fence() });
			app.touch();
		},
		branch: async ({ unnamed }) => {
			scene("branch");
			live();
			await app.split(storyId, "branch", { title: text(unnamed) });
		},
		bookmark: async () => {
			scene("bookmark");
			const [viewerId, last] = [story().personaId ?? null, events().at(-1)];
			live();
			if (viewerId && last) await app.marks.add(storyId, viewerId, last);
		},
		time: async ({ unnamed }) => {
			const now = Number(story().clock.effectiveClockAtMs);
			const next = shifted(now, text(unnamed));
			if (text(unnamed).trim() && next === null) throw fail("errNotANumber", { name: "time", value: text(unnamed) });
			if (next !== null) {
				shared("time");
				live();
				await app.setClock(storyId, { clockAtMs: String(next), driver: story().clock.driver });
			}
			return new Date(next ?? now).toLocaleString();
		},
		search: () => app.search(storyId),
		agent: ({ unnamed }) => app.openAgent(storyId, text(unnamed).trim()),
		roll: ({ unnamed }) => {
			const sum = roll(text(unnamed).trim() || "1d6");
			if (sum === null) throw fail("errNotANumber", { name: "roll", value: text(unnamed) });
			return String(sum);
		},
		"qr-set-on": ({ unnamed }) => setEnabled(text(unnamed), true),
		"qr-set-off": ({ unnamed }) => setEnabled(text(unnamed), false),
		"qr-chat-set-on": ({ unnamed }) => setEnabled(text(unnamed), true),
		"qr-chat-set-off": ({ unnamed }) => setEnabled(text(unnamed), false),
		echo: ({ named, unnamed }) => {
			live();
			showInfo([text(named.title), text(unnamed)].filter(Boolean).join(" · "));
		},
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
		...variables(storyVars),
		...variables(globalVars),
	};
	const macros: Record<string, (arg?: string) => string | Tainted> = {
		char: () => others()[0]?.name ?? "",
		charifnotgroup: () => others()[0]?.name ?? "",
		group: () => others().map(p => p.name).join(", "),
		groupnotmuted: () => others().map(p => p.name).join(", "),
		user: () => persona()?.name ?? "",
		getvar: arg => readStory((arg ?? "").trim()),
		getglobalvar: arg => readGlobal((arg ?? "").trim()),
		input: () => {
			const draft = app.unsent.draft(field());
			// Words that are to go out as they are cannot become part of a command.
			if (draft.literalDraft) throw fail("errLiteralInput");
			if (draft.privateDraft) latch();
			return draft.text;
		},
		newline: () => "\n",
		lastmessage: () => said(events().at(-1)),
		lastmessageid: () => String(Math.max(0, events().length - 1)),
		lastcharmessage: () => said(events().findLast(e => !timeline.mine(e))),
		lastusermessage: () => said(events().findLast(e => timeline.mine(e))),
	};
	return {
		commands: table,
		unsupported: UNSUPPORTED,
		stopped,
		changed,
		session,
		setInput,
		variable: name => (name in vars.values ? readStory(name) : name in globals ? readGlobal(name) : undefined),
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
	const { app, storyId, channel } = place;
	// Everything this run reads, writes and shows belongs to who may see what now. A change ends it.
	const execEpoch = app.personaEpoch;
	const seen = app.fence();
	const live = () => app.personaEpoch === execEpoch;
	let last = "";
	try {
		const saved = await app.commands.storyVariablesV1(storyId, null, channel);
		if (!live()) return;
		const vars: Vars = {
			values: Object.fromEntries(saved.variables.map(v => [v.key, plainValue(v.valueJson)])),
			taint: new Map(saved.variables.filter(v => v.tainted).map(v => [v.key, VAR_DATA])),
			audience: new Set(saved.variables.filter(v => v.varScope === "audience").map(v => v.key)),
		};
		const env = environment(place, vars, () => stopped() || !live());
		env.trace = name => (last = name);
		try {
			const { pipe, pipeTaint, stopped: cut } = await runScript(source, env);
			if (!live()) return;
			if (cut) showInfo(t("slash.stopped"));
			else if ((last === "gen" || last === "genraw") && pipe) env.setInput(pipe, pipeTaint | VAR_DATA);
			else if (shows.has(last)) showInfo(pipe || "—");
		} finally {
			// What was changed before a failure stays changed, unless who may see what changed meanwhile.
			if (env.changed.size && live()) {
				const changed = [...env.changed];
				await app.commands.storyVariablesSetV1(storyId, changed.map(key => ({ key, valueJson: jsonOf(vars.values[key]) })), channel, changed.filter(key => vars.taint.has(key)), seen.expectedVisibilityEpoch, seen.expectedRestoreGeneration);
				app.touch();
			}
		}
	} catch (error) {
		if (live()) showError(t("slash.failed"), error instanceof ScriptError ? error.message : error);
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
