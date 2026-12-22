import type { AppSettingsV1_Serialize as Settings, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { cssOf } from "./themes";
import { setLanguage } from "$/i18n/index.svelte";

const builtIn = [
	{ id: "sketchbook", name: "Sketchbook" },
	{ id: "blush", name: "Blush" },
];
/** The app's own themes and those the person made. */
let own = $state.raw<{ id: string; name: string }[]>([]);
export const themes = () => [...builtIn, ...own];
export const isBuiltIn = (id: string) => builtIn.some(x => x.id === id);
export type Appearance = Pick<Settings, "theme" | "colorMode" | "language">;

const KEY = "sandcastle.appearance";
const dark = () => window.matchMedia("(prefers-color-scheme: dark)");
let mode = $state<"light" | "dark">("light");
/** What the brightness setting comes to right now. */
export const shownMode = () => mode;
let current: Appearance = { theme: "sketchbook", colorMode: "system", language: "ko" };

function paint() {
	const root = document.documentElement;
	const isDark = current.colorMode === "dark" || (current.colorMode === "system" && dark().matches);
	root.dataset.theme = themes().some(x => x.id === current.theme) ? current.theme : builtIn[0].id;
	root.dataset.mode = mode = isDark ? "dark" : "light";
	// Android draws its status icons over the page.
	(window as { SandcastleBars?: { setDark(dark: boolean): void } }).SandcastleBars?.setDark(isDark);
}
export function applyAppearance(next: Appearance) {
	current = { theme: next.theme, colorMode: next.colorMode, language: next.language };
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
function wear(items: { id: string; name: string }[], css: string) {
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
	const names = items.map(({ id, name }) => ({ id, name }));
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
