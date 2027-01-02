const KEY = "sandcastle.keys";
/** What can be done with the keyboard, and the keys it has at first. Null has none until the person gives it some. */
const FIRST = {
	search: "Ctrl+KeyK",
	newStory: "Ctrl+KeyN",
	settings: "Ctrl+Comma",
	home: "Alt+Home",
	back: "Alt+ArrowLeft",
	forward: "Alt+ArrowRight",
	left: "Ctrl+KeyB",
	right: "Ctrl+Alt+KeyB",
	play: null,
	previousTrack: null,
	nextTrack: null,
} as const satisfies Record<string, string | null>;
export type Action = keyof typeof FIRST;
export const actions = Object.keys(FIRST) as Action[];

const MODIFIERS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph"]);
/** Writing needs these everywhere. */
const WRITING = new Set(["KeyA", "KeyC", "KeyV", "KeyX", "KeyY", "KeyZ"]);
const alone = (code: string) => /^F\d{1,2}$/.test(code);

/** The keys of a press, named by where they lie, so that they are the same while Korean is written. */
export function pressed(e: KeyboardEvent): string | null {
	if (e.isComposing || MODIFIERS.has(e.key) || !e.code) return null;
	return [(e.ctrlKey || e.metaKey) && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.code].filter(Boolean).join("+");
}
/** Whether these can stand for something: words are still to be written with the rest. */
export function usable(keys: string): boolean {
	const parts = keys.split("+");
	const code = parts.at(-1)!;
	if (parts.length === 2 && parts[0] === "Ctrl" && WRITING.has(code)) return false;
	return alone(code) || parts.includes("Ctrl") || parts.includes("Alt");
}
const NAMES: Record<string, string> = { Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Minus: "-", Equal: "=", Backquote: "`", ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Space: "Space" };
export const named = (keys: string) => keys.split("+").map(part => NAMES[part] ?? part.replace(/^(?:Key|Digit)/, ""));

/** The keyboard belongs to this device, so its keys are not synced settings. */
export function createKeys() {
	let own = $state.raw<Partial<Record<Action, string | null>>>({});
	try {
		const saved: unknown = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		if (saved && typeof saved === "object") own = Object.fromEntries(Object.entries(saved).filter(([action, keys]) => action in FIRST && (keys === null || (typeof keys === "string" && usable(keys)))));
	} catch {
		localStorage.removeItem(KEY);
	}
	const of = (action: Action): string | null => (action in own ? (own[action] ?? null) : FIRST[action]);
	const at = (keys: string) => actions.find(action => of(action) === keys);
	function put(next: typeof own) {
		// What is as it was at first follows the app when that changes.
		own = Object.fromEntries(Object.entries(next).filter(([action, keys]) => keys !== FIRST[action as Action]));
		localStorage.setItem(KEY, JSON.stringify(own));
	}
	return {
		of,
		at,
		get changed() {
			return Object.keys(own).length > 0;
		},
		/** Keys stand for one thing. They are taken from what had them, which is told back. */
		set(action: Action, keys: string | null): Action | null {
			const before = keys ? at(keys) : undefined;
			put({ ...own, ...(before && before !== action ? { [before]: null } : {}), [action]: keys });
			return before && before !== action ? before : null;
		},
		/** Whether it stands for something else than at first. */
		has: (action: Action) => action in own,
		/** Gives back what it stood for at first, taken from what has it now. */
		revert: (action: Action) => put({ ...own, [action]: FIRST[action] }),
		reset: () => put({}),
	};
}
export type Keys = ReturnType<typeof createKeys>;
