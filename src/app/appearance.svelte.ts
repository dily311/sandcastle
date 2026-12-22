import type { AppSettingsV1_Serialize as Settings, MessageStyleV1 as MessageStyle, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { cssOf, themeOf } from "./themes";
import { setLanguage, t } from "$/i18n/index.svelte";

export interface Dress {
	id: string;
	name: string;
	/** Talks look like a messenger. */
	bubbles?: boolean;
}
/** Worn in disguise mode until another is picked. */
export const MESSENGER = "kakao";
const builtIn: Dress[] = [
	{ id: "sketchbook", name: "Sketchbook" },
	{ id: "blush", name: "Blush" },
	{ id: MESSENGER, name: "", bubbles: true },
];
/** The app's own themes and those the person made. */
let own = $state.raw<Dress[]>([]);
export const themes = (): Dress[] => [...builtIn.map(x => (x.id === MESSENGER ? { ...x, name: t("theme.kakao") } : x)), ...own];
export const isBuiltIn = (id: string) => builtIn.some(x => x.id === id);
export type Appearance = Pick<Settings, "theme" | "colorMode" | "language"> & { messages: MessageStyle };

const KEY = "sandcastle.appearance";
const dark = () => window.matchMedia("(prefers-color-scheme: dark)");
let mode = $state<"light" | "dark">("light");
/** What the brightness setting comes to right now. */
export const shownMode = () => mode;
/** What the open story wears. Not kept: the next start is not in a story yet. */
let story: string | null = null;
let current: Appearance = { theme: "sketchbook", colorMode: "system", language: "ko", messages: "theme" };

function paint() {
	const root = document.documentElement;
	const isDark = current.colorMode === "dark" || (current.colorMode === "system" && dark().matches);
	const all = [...builtIn, ...own];
	const worn = all.find(x => x.id === story) ?? all.find(x => x.id === current.theme) ?? builtIn[0];
	root.dataset.theme = worn.id;
	root.toggleAttribute("data-bubbles", worn.bubbles === true);
	root.dataset.messages = current.messages !== "theme" ? current.messages : worn.bubbles ? "bubble" : "plain";
	root.dataset.mode = mode = isDark ? "dark" : "light";
	// Android draws its status icons over the page.
	(window as { SandcastleBars?: { setDark(dark: boolean): void } }).SandcastleBars?.setDark(isDark);
}
export function wearForStory(theme: string | null) {
	story = theme;
	paint();
}
export function applyAppearance(next: Appearance) {
	current = { theme: next.theme, colorMode: next.colorMode, language: next.language, messages: next.messages };
	localStorage.setItem(KEY, JSON.stringify(current));
	setLanguage(current.language);
	paint();
}
/** The settings file is read later than the first paint, so the last look is kept here too. */
export function restoreAppearance() {
	try {
		current = { ...current, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
	} catch {
		localStorage.removeItem(KEY);
	}
	setLanguage(current.language);
	paint();
	dark().addEventListener("change", paint);
}

const OWN = "sandcastle.themes";
function wear(items: Dress[], css: string) {
	let sheet = document.getElementById("own-themes");
	if (!sheet) {
		sheet = document.createElement("style");
		sheet.id = "own-themes";
		document.head.append(sheet);
	}
	sheet.textContent = css;
	own = items;
	paint();
}
/** Puts the person's themes into the page, and keeps them for the next start, before the library is there. */
export function setOwnThemes(items: Pick<Item, "id" | "name" | "dataJson">[]) {
	const css = cssOf(items);
	const names = items.map(({ id, name, dataJson }) => ({ id, name, bubbles: themeOf({ dataJson }).bubbles }));
	localStorage.setItem(OWN, JSON.stringify({ names, css }));
	wear(names, css);
}
export function restoreOwnThemes() {
	try {
		const { names, css } = JSON.parse(localStorage.getItem(OWN) ?? "{}");
		if (Array.isArray(names) && typeof css === "string") wear(names, css);
	} catch {
		localStorage.removeItem(OWN);
	}
}
