import type { AppSettingsV1_Serialize as Settings } from "$/lib/bindings";
import { setLanguage } from "$/i18n/index.svelte";

export const themes = [
	{ id: "sketchbook", name: "Sketchbook" },
	{ id: "blush", name: "Blush" },
];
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
	root.dataset.theme = themes.some(x => x.id === current.theme) ? current.theme : themes[0].id;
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
