import type { AppSettingsV1_Serialize as Settings, MessageLookV1_Serialize as MessageLook, MessageStyleV1 as MessageStyle, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { DEFAULT_THEME, THEMES, type Mode } from "$/lib/design/themes";
import { ensureThemeLoaded, isThemeLoaded } from "$/lib/design/themes/load";
import { namespacedKey } from "$/lib/storageNamespace";
import { cssOf, themeOf } from "./themes";
import { setDateFormat } from "$/ui/dateFormat.svelte";
import { setLanguage, t, type TextKey } from "$/i18n/index.svelte";

export interface Dress {
	id: string;
	name: string;
	/** Talks look like a messenger. */
	bubbles?: boolean;
}
/** Worn in disguise mode until another is picked. */
export const MESSENGER = "kakao";
const builtIn: Dress[] = THEMES.map(({ id }) => ({ id, name: "", bubbles: id === MESSENGER }));
/** The app's own themes and those the person made. */
let own = $state.raw<Dress[]>([]);
export const themes = (): Dress[] => [...builtIn.map(x => ({ ...x, name: t(`theme.${x.id}` as TextKey) })), ...own];
export const isBuiltIn = (id: string) => builtIn.some(x => x.id === id);
/** The theme that is really worn for a saved one, which may be gone. */
export const wornId = (id: string) => ([...builtIn, ...own].some(x => x.id === id) ? id : DEFAULT_THEME);
/** What `data-theme` says for a theme. One that has no dark version stays light. */
export function dressed(id: string, mode: Mode): string {
	const light = THEMES.some(x => x.id === id && !(x.modes as readonly Mode[]).includes("dark"));
	return mode === "dark" && !light ? `${id}-dark` : id;
}
export type Appearance = Pick<Settings, "theme" | "themePicture" | "colorMode" | "language"> & Pick<MessageLook, "speech" | "names"> & { messages: MessageStyle; dateFormat?: string };

const KEY = "sandcastle.appearance";
const DEFAULT_APPEARANCE: Appearance = { theme: DEFAULT_THEME, colorMode: "system", language: "ko", messages: "theme", themePicture: true, speech: "plain", names: "plain" };
const dark = () => window.matchMedia("(prefers-color-scheme: dark)");
let mode = $state<Mode>("light");
/** What the brightness setting comes to right now. */
export const shownMode = () => mode;
/** What the open story wears. Not kept: the next start is not in a story yet. */
let story: string | null = null;
let current: Appearance = { ...DEFAULT_APPEARANCE };
let watchingDark = false;

/** Counts the looks asked for, so a theme that arrives late never covers a later one. */
let asked = 0;
let ready: Promise<void> = Promise.resolve();
/** Settles once the look asked for last is on the page. */
export const appearanceReady = () => ready;

function paint() {
	const isDark = current.colorMode === "dark" || (current.colorMode === "system" && dark().matches);
	const all = [...builtIn, ...own];
	const worn = all.find(x => x.id === story) ?? all.find(x => x.id === wornId(current.theme))!;
	const shown = isDark ? "dark" : "light";
	const turn = ++asked;
	const put = () => {
		if (turn !== asked) return;
		const root = document.documentElement;
		mode = shown;
		root.dataset.theme = dressed(worn.id, shown);
		root.toggleAttribute("data-bubbles", worn.bubbles === true);
		root.dataset.messages = current.messages !== "theme" ? current.messages : worn.bubbles ? "bubble" : "plain";
		root.dataset.picture = current.themePicture ? "on" : "off";
		root.dataset.speech = current.speech;
		root.dataset.names = current.names;
		// Android draws its status icons over the page.
		(window as { SandcastleBars?: { setDark(dark: boolean): void } }).SandcastleBars?.setDark(getComputedStyle(root).colorScheme === "dark");
	};
	if (isThemeLoaded(worn.id)) {
		put();
		ready = Promise.resolve();
	} else {
		// A sheet that cannot be fetched still leaves the theme worn, with the shared values under it.
		ready = ensureThemeLoaded(worn.id).catch(() => {}).then(put);
	}
}
export function wearForStory(theme: string | null) {
	story = theme;
	paint();
}
export function applyAppearance(next: Appearance) {
	current = { theme: next.theme, colorMode: next.colorMode, language: next.language, dateFormat: next.dateFormat ?? "", messages: next.messages, themePicture: next.themePicture, speech: next.speech, names: next.names };
	localStorage.setItem(namespacedKey(KEY), JSON.stringify(current));
	setLanguage(current.language);
	setDateFormat(current.dateFormat ?? "");
	paint();
}
/** The settings file is read later than the first paint, so the last look is kept here too. */
function restoreAppearance() {
	const storageKey = namespacedKey(KEY);
	try {
		current = { ...DEFAULT_APPEARANCE, ...JSON.parse(localStorage.getItem(storageKey) ?? "{}") };
	} catch {
		current = { ...DEFAULT_APPEARANCE };
		localStorage.removeItem(storageKey);
	}
	setLanguage(current.language);
	setDateFormat(current.dateFormat ?? "");
	paint();
	if (!watchingDark) {
		watchingDark = true;
		dark().addEventListener("change", paint);
	}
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
	localStorage.setItem(namespacedKey(OWN), JSON.stringify({ names, css }));
	wear(names, css);
}
function restoreOwnThemes() {
	const storageKey = namespacedKey(OWN);
	try {
		const raw = localStorage.getItem(storageKey);
		if (!raw) {
			if (own.length) wear([], "");
			return;
		}
		const { names, css } = JSON.parse(raw);
		if (Array.isArray(names) && typeof css === "string") wear(names, css);
	} catch {
		localStorage.removeItem(storageKey);
	}
}

/** The themes and the look kept under the storage namespace in use: the local one, or that of the host a remote session reads. */
export function restoreForCurrentNamespace(): Promise<void> {
	restoreOwnThemes();
	restoreAppearance();
	return appearanceReady();
}
