import { untrack } from "svelte";
import type { AppSettingsV1_Serialize as Settings, MessageLookV1_Serialize as MessageLook, MessageStyleV1 as MessageStyle, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { DEFAULT_THEME, THEMES, type Mode } from "$/lib/design/themes";
import { ensureThemeLoaded, isThemeLoaded } from "$/lib/design/themes/load";
import { namespacedKey } from "$/lib/storageNamespace";
import { cssOf, themeOf, type ThemeAppearance } from "./themes";
import { readSnippets, snippetCss, type ThemeSnippet } from "./themeSnippets";
import { lookFrom, wearLook } from "./side/look";
import { setDateFormat } from "$/ui/dateFormat.svelte";
import { setLanguage, t, type TextKey } from "$/i18n/index.svelte";

export interface Dress {
	id: string;
	name: string;
	/** Talks look like a messenger. */
	bubbles?: boolean;
	appearance?: ThemeAppearance;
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
export type Appearance = Pick<Settings, "theme" | "themePicture" | "colorMode" | "language"> & Pick<MessageLook, "speech" | "names"> & { messages: MessageStyle; dateFormat?: string; textLook?: Settings["textLook"]; disguised?: boolean };

const KEY = "sandcastle.appearance";
const DEFAULT_APPEARANCE: Appearance = { theme: DEFAULT_THEME, colorMode: "system", language: "ko", messages: "theme", themePicture: true, speech: "plain", names: "plain" };
const dark = () => window.matchMedia("(prefers-color-scheme: dark)");
let mode = $state<Mode>("light");
/** What the brightness setting comes to right now. */
export const shownMode = () => mode;
/** What the open story wears. Not kept: the next start is not in a story yet. */
let story = $state<string | null>(null);
let current = $state.raw<Appearance>({ ...DEFAULT_APPEARANCE });
let watchingDark = false;
let snippetsAllowed = $state(true);
const SNIPPETS_DISABLED = "sandcastle.themeSnippetsDisabled";
export const themeSnippetsAllowed = () => snippetsAllowed;
export function allowThemeSnippets(allow: boolean) {
	snippetsAllowed = allow;
	localStorage.setItem(SNIPPETS_DISABLED, allow ? "0" : "1");
	paint();
}

/** Counts the looks asked for, so a theme that arrives late never covers a later one. */
let asked = 0;
let ready: Promise<void> = Promise.resolve();
/** Settles once the look asked for last is on the page. */
export const appearanceReady = () => ready;

function activeDress() {
	const all = [...builtIn, ...own];
	return all.find(x => x.id === (current.disguised ? null : story)) ?? all.find(x => x.id === wornId(current.theme))!;
}
const activeOverride = () => current.disguised ? undefined : activeDress().appearance;
export function effectiveMessageLook(settings?: Settings | null): MessageLook | undefined {
	return settings ? { ...settings.messageLook, ...activeOverride()?.message, ...(current.disguised ? { style: "theme" as const, speech: "plain" as const, names: "plain" as const } : {}) } : undefined;
}
export function effectiveNoticePlace(settings?: Settings | null) {
	return settings ? (current.disguised ? settings.noticePlace : own.find(x => x.id === settings.theme)?.appearance?.noticePlace ?? settings.noticePlace) : undefined;
}
export function effectiveTextLook(textLook: Settings["textLook"]): Settings["textLook"] {
	return { ...textLook, size: activeOverride()?.textSize ?? textLook.size };
}
function paint() {
	if (!snippetsAllowed || current.disguised) document.documentElement.removeAttribute("data-custom-snippets");
	const isDark = current.colorMode === "dark" || (current.colorMode === "system" && dark().matches);
	const worn = activeDress();
	const style = activeOverride()?.message?.style ?? current.messages;
	const shown = isDark ? "dark" : "light";
	const turn = ++asked;
	const put = () => {
		if (turn !== asked) return;
		const root = document.documentElement;
		mode = shown;
		root.dataset.theme = dressed(worn.id, shown);
		root.toggleAttribute("data-bubbles", worn.bubbles === true);
		root.toggleAttribute("data-custom-snippets", snippetsAllowed && !current.disguised);
		root.dataset.messages = style !== "theme" ? style : worn.bubbles ? "bubble" : "plain";
		if (current.textLook) wearLook(lookFrom(effectiveTextLook(current.textLook)));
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
	// Painting reads reactive appearance state, but the route effect must track only the selected story theme.
	untrack(paint);
}
export function applyAppearance(next: Appearance) {
	current = { theme: next.theme, colorMode: next.colorMode, language: next.language, dateFormat: next.dateFormat ?? "", textLook: next.textLook, disguised: next.disguised, messages: next.messages, themePicture: next.themePicture, speech: next.speech, names: next.names };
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
function setSheet(id: string, css: string) {
	let sheet = document.getElementById(id);
	if (!sheet) {
		sheet = document.createElement("style");
		sheet.id = id;
		document.head.append(sheet);
	}
	sheet.textContent = css;
}

const SNIPPETS = "sandcastle.globalSnippets";
let snippets = $state.raw<ThemeSnippet[]>([]);
export const globalSnippets = () => snippets;

function wearSnippets(items: ThemeSnippet[]) {
	snippets = items;
	setSheet("global-snippets", snippetCss(items).join("\n"));
}

export function setGlobalSnippets(items: ThemeSnippet[]) {
	const safe = readSnippets(items);
	localStorage.setItem(namespacedKey(SNIPPETS), JSON.stringify(safe));
	wearSnippets(safe);
}

function restoreSnippets() {
	try {
		wearSnippets(readSnippets(JSON.parse(localStorage.getItem(namespacedKey(SNIPPETS)) ?? "[]")));
	} catch {
		wearSnippets([]);
	}
}

function wear(items: Dress[], css: string) {
	setSheet("own-themes", css);
	own = items;
	paint();
}
/** Puts the person's themes into the page, and keeps them for the next start, before the library is there. */
export function setOwnThemes(items: Pick<Item, "id" | "name" | "dataJson">[]) {
	const css = cssOf(items);
	const names = items.map(({ id, name, dataJson }) => { const theme = themeOf({ dataJson }); return { id, name, bubbles: theme.bubbles, appearance: theme.appearance }; });
	localStorage.setItem(namespacedKey(OWN), JSON.stringify({ items }));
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
		const { items } = JSON.parse(raw);
		const safe = Array.isArray(items) ? items.filter((item): item is Pick<Item, "id" | "name" | "dataJson"> => item && typeof item.id === "string" && typeof item.name === "string" && typeof item.dataJson === "string") : [];
		setOwnThemes(safe);
	} catch {
		localStorage.removeItem(storageKey);
		wear([], "");
	}
}

/** The themes and the look kept under the storage namespace in use: the local one, or that of the host a remote session reads. */
export function restoreForCurrentNamespace(): Promise<void> {
	snippetsAllowed = localStorage.getItem(SNIPPETS_DISABLED) !== "1";
	restoreOwnThemes();
	restoreSnippets();
	restoreAppearance();
	return appearanceReady();
}
