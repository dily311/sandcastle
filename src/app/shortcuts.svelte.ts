// 단축키·명령 팔레트가 같이 쓰는 동작 목록 (5-C-1). VS Code·Obsidian처럼 동작마다 id·이름·기본 키를 두고,
// 사용자가 바꾼 키는 이 기기에만 저장한다(localStorage — 언어 선택과 같은 기기 전용 값; 데스크톱과 Android의 키보드가 달라서).
// 입력칸에서 글을 쓰는 중에는 Ctrl/Alt가 없는 키를 가로채지 않는다.
import { nav, type Page } from "./nav.svelte";
import { layout } from "./layout.svelte";
import { panel } from "./panel.svelte";
import { plugins, type PluginId } from "$shared/stores/plugins.svelte";
import { silentSend } from "./silentSend.svelte";

export type ActionGroup = "nav" | "view" | "app";

export interface Action {
	id: string;
	/** locales 키 */
	labelKey: string;
	group: ActionGroup;
	/** 기본 키 ("Mod" = Windows·Android는 Ctrl, macOS는 ⌘) */
	defaultKeys: string[];
	run: () => void;
	/** 지금 쓸 수 있는가 (꺼진 기능의 화면 등) */
	available?: () => boolean;
}

const go = (page: Page, plugin?: PluginId): Pick<Action, "run" | "available"> => ({
	run: () => nav.go({ page } as never),
	available: plugin ? () => plugins.on(plugin) : undefined,
});

/** 팔레트를 여닫는 것은 AppShell이 붙인다 (화면 상태) */
export const palette = $state({ open: false });

export const ACTIONS: Action[] = [
	{ id: "app.palette", labelKey: "shortcuts.palette", group: "app", defaultKeys: ["Mod+K"], run: () => (palette.open = !palette.open) },
	{ id: "nav.home", labelKey: "nav.home", group: "nav", defaultKeys: ["Mod+1"], ...go("home") },
	{ id: "nav.character", labelKey: "nav.character", group: "nav", defaultKeys: ["Mod+2"], ...go("character") },
	{ id: "nav.phone", labelKey: "nav.phone", group: "nav", defaultKeys: ["Mod+3"], ...go("phone", "phone") },
	{ id: "nav.game", labelKey: "nav.game", group: "nav", defaultKeys: ["Mod+4"], ...go("game", "game") },
	{ id: "nav.lorebook", labelKey: "nav.lorebook", group: "nav", defaultKeys: ["Mod+5"], ...go("lorebook") },
	{ id: "nav.images", labelKey: "nav.images", group: "nav", defaultKeys: ["Mod+6"], ...go("images") },
	{ id: "nav.persona", labelKey: "shortcuts.persona", group: "nav", defaultKeys: [], ...go("persona") },
	{ id: "nav.settings", labelKey: "nav.settings", group: "nav", defaultKeys: ["Mod+,"], ...go("settings") },
	{ id: "nav.shortcuts", labelKey: "shortcuts.openShortcuts", group: "nav", defaultKeys: ["Mod+/"], run: () => nav.go({ page: "settings", tab: "shortcut" }) },
	{ id: "nav.back", labelKey: "shortcuts.back", group: "nav", defaultKeys: ["Alt+ArrowLeft"], run: () => nav.back() },
	{ id: "nav.forward", labelKey: "shortcuts.forward", group: "nav", defaultKeys: ["Alt+ArrowRight"], run: () => nav.forward() },
	{ id: "view.sidebar", labelKey: "shortcuts.toggleSidebar", group: "view", defaultKeys: ["Mod+B"], run: () => layout.toggleSidebar() },
	{ id: "view.panel", labelKey: "shortcuts.togglePanel", group: "view", defaultKeys: ["Mod+J"], run: () => panel.toggle(), available: () => panel.tabs.length > 0 },
	// 몰래 보내기 (5-L-3): 응답 없이 지금 입력을 저장 — 폰 대화방·일반 대화 입력칸
	{ id: "chat.silentSend", labelKey: "shortcuts.silentSend", group: "app", defaultKeys: ["Mod+Shift+Enter"], run: () => silentSend.run(), available: () => silentSend.available },
];

const isMac = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/i.test(navigator.platform || navigator.userAgent);

/** 키 이름을 저장 형식으로 (글자는 대문자, 그 밖은 KeyboardEvent.key 그대로) */
function keyName(key: string): string | null {
	if (["Control", "Shift", "Alt", "Meta", "OS", "Dead", "Unidentified", "Process"].includes(key)) return null;
	if (key === " ") return "Space";
	return key.length === 1 ? key.toUpperCase() : key;
}

/** 눌린 키 → "Mod+Shift+K" 같은 글. 수정 키만 눌렸으면 null */
export function comboOf(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">, mac = isMac()): string | null {
	const key = keyName(e.key);
	if (!key) return null;
	const parts: string[] = [];
	if (mac ? e.metaKey : e.ctrlKey) parts.push("Mod");
	if (mac && e.ctrlKey) parts.push("Ctrl");
	if (e.altKey) parts.push("Alt");
	// Shift는 글자가 아닌 키(또는 다른 수정 키와 함께)에서만 — "?"처럼 Shift로 만든 글자는 글자 자체로 본다
	if (e.shiftKey && (key.length > 1 || parts.length)) parts.push("Shift");
	parts.push(key);
	return parts.join("+");
}

/** 화면에 보일 글자들 */
export function displayKeys(combo: string, mac = isMac()): string[] {
	const names: Record<string, string> = { Mod: mac ? "⌘" : "Ctrl", Alt: mac ? "⌥" : "Alt", Shift: mac ? "⇧" : "Shift", ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Escape: "Esc" };
	return combo.split("+").map((p) => names[p] ?? p);
}

const STORE = "sc.shortcuts";

function load(): Record<string, string[]> {
	try {
		const v = JSON.parse(localStorage.getItem(STORE) ?? "{}");
		return v && typeof v === "object" ? v : {};
	} catch {
		return {};
	}
}

class Shortcuts {
	/** 사용자가 바꾼 키 (동작 id → 키들, 빈 배열 = 키 없음) */
	overrides = $state<Record<string, string[]>>(load());
	/** 설정 화면에서 새 키를 기록하는 중 (그동안 단축키를 실행하지 않음) */
	recording = $state(false);

	keysOf(id: string): string[] {
		return this.overrides[id] ?? ACTIONS.find((a) => a.id === id)?.defaultKeys ?? [];
	}
	isDefault(id: string) {
		return !(id in this.overrides);
	}
	/** 이 키를 이미 쓰는 다른 동작 */
	conflict(combo: string, exceptId?: string): Action | undefined {
		return ACTIONS.find((a) => a.id !== exceptId && this.keysOf(a.id).includes(combo));
	}
	set(id: string, keys: string[]) {
		this.overrides = { ...this.overrides, [id]: keys };
		this.save();
	}
	reset(id: string) {
		const { [id]: _old, ...rest } = this.overrides;
		void _old;
		this.overrides = rest;
		this.save();
	}
	resetAll() {
		this.overrides = {};
		this.save();
	}
	private save() {
		try {
			if (Object.keys(this.overrides).length) localStorage.setItem(STORE, JSON.stringify(this.overrides));
			else localStorage.removeItem(STORE);
		} catch {
			/* 저장 실패는 무시 (이번 실행 동안만) */
		}
	}

	/** 눌린 키에 맞는 동작을 찾아 실행. 실행했으면 true. only: 이 동작들만 (메신저·대화방 창) */
	handle(e: KeyboardEvent, only?: string[]): boolean {
		if (this.recording || e.defaultPrevented || e.isComposing) return false;
		const combo = comboOf(e);
		if (!combo) return false;
		const typing = e.target instanceof HTMLElement && e.target.closest("input, textarea, select, [contenteditable='true']");
		if (typing && !/^(Mod|Ctrl|Alt)\+/.test(combo)) return false;
		const action = ACTIONS.find((a) => (!only || only.includes(a.id)) && this.keysOf(a.id).includes(combo) && (a.available?.() ?? true));
		if (!action) return false;
		e.preventDefault();
		action.run();
		return true;
	}
}

export const shortcuts = new Shortcuts();
