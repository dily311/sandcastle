import type { AppSettingsV1_Serialize as Settings, MessageLookV1_Serialize as MessageLook, LibraryItemV1_Serialize as Item } from "$/lib/bindings";
import { DEFAULT_THEME } from "$/lib/design/themes";
import { dressed } from "./appearance.svelte";
import { readSnippets, snippetRegions, snippetStyle, type ThemeSnippet } from "./themeSnippets";

/** Every color a theme decides, grouped as people look for them. */
export const colorGroups = {
	grounds: ["bg-app", "bg-sidebar", "bg-main", "bg-chat", "bg-sunken", "bg-active"],
	text: ["text-primary", "text-secondary"],
	accent: ["accent", "accent-soft", "accent-contrast"],
	hues: ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"].flatMap(hue => [hue, `${hue}-soft`]),
} as const;
export const colorNames: string[] = Object.values(colorGroups).flat();
const hueNames = ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"];
/** The tokens each saved color is worn as. The first one is where it is read from. */
const tokens: Record<string, string[]> = {
	"bg-app": ["canvas"],
	"bg-sidebar": ["nav", "panel"],
	"bg-main": ["main", "popover", "field", "card", "on-inverse", "knob", "knob-on"],
	"bg-chat": ["chat"],
	"bg-sunken": ["sunken", "quote", "composer"],
	"bg-active": ["selected", "button", "line", ...["global", "character", "story"].map(scope => `scope-${scope}`)],
	"text-primary": ["text", "on-selected", "accent-text", "tone-shift", "inverse", ...["global", "character", "story"].map(scope => `on-scope-${scope}`)],
	"text-secondary": ["text-soft", "text-faint", "label", "focus", "switch-on"],
	accent: ["accent", "badge"],
	"accent-soft": ["accent-soft"],
	"accent-contrast": ["on-accent", "on-badge"],
	...Object.fromEntries(hueNames.flatMap(hue => [[hue, [`${hue}-text`, `${hue}-fill`]], [`${hue}-soft`, [`${hue}-soft`, `${hue}-mark`]]])),
};
export type Palette = Record<string, string>;
export interface Theme {
	light: Palette;
	dark: Palette;
	/** Talks look like a messenger. */
	bubbles: boolean;
	appearance?: ThemeAppearance;
	snippets?: ThemeSnippet[];
	snippetsEnabled?: boolean;
}
export const messageStyles = ["theme", "plain", "card", "bubble", "stage", "script"] as const;
export const faceShapes = ["circle", "rounded", "portrait", "none"] as const;
export const noticePlaces = ["top_left", "top", "top_right", "bottom_left", "bottom", "bottom_right"] as const;
export interface ThemeAppearance {
	message?: Partial<Pick<MessageLook, "style" | "characterFace" | "personaFace">>;
	noticePlace?: Settings["noticePlace"];
	textSize?: number;
}
const object = (raw: unknown): Record<string, unknown> => raw && typeof raw === "object" && !Array.isArray(raw) ? raw as Record<string, unknown> : {};
const valid = <T extends string>(raw: unknown, choices: readonly T[]): T | undefined => choices.find(value => value === raw);
export function cleanAppearance(raw: unknown): ThemeAppearance | undefined {
	const input = object(raw);
	const message = object(input.message);
	const style = valid(message.style, messageStyles);
	const characterFace = valid(message.characterFace, faceShapes);
	const personaFace = valid(message.personaFace, faceShapes);
	const noticePlace = valid(input.noticePlace, noticePlaces);
	const textSize = typeof input.textSize === "number" && Number.isInteger(input.textSize) && input.textSize >= 80 && input.textSize <= 150 ? input.textSize : undefined;
	const out = {
		...(style || characterFace || personaFace ? { message: { ...(style ? { style } : {}), ...(characterFace ? { characterFace } : {}), ...(personaFace ? { personaFace } : {}) } } : {}),
		...(noticePlace ? { noticePlace } : {}),
		...(textSize !== undefined ? { textSize } : {}),
	};
	return Object.keys(out).length ? out : undefined;
}
const HEX = /^#[0-9a-f]{6}$/i;
const clean = (raw: unknown): Palette => Object.fromEntries(Object.entries(raw && typeof raw === "object" ? raw : {}).filter(([name, value]) => colorNames.includes(name) && typeof value === "string" && HEX.test(value)));
export function themeOf(item: Pick<Item, "dataJson">): Theme {
	try {
		const { light, dark, bubbles, appearance: raw, snippets: rawSnippets, snippetsEnabled } = JSON.parse(item.dataJson);
		const snippets = readSnippets(rawSnippets);
		const appearance = cleanAppearance(raw);
		return { light: clean(light), dark: clean(dark), bubbles: bubbles === true, ...(appearance ? { appearance } : {}), ...(snippets.length ? { snippets, snippetsEnabled: snippetsEnabled === true } : {}) };
	} catch {
		return { light: {}, dark: {}, bubbles: false };
	}
}
/** What a theme looks like right now, to start a new one from. */
export function paletteOf(theme: string, mode: "light" | "dark"): Palette {
	const probe = document.createElement("div");
	probe.dataset.theme = dressed(theme, mode);
	document.body.append(probe);
	const style = getComputedStyle(probe);
	const colors = Object.fromEntries(colorNames.map(name => [name, style.getPropertyValue(`--color-${tokens[name][0]}`).trim()]));
	probe.remove();
	return clean(colors);
}
/** A theme from a file. Colors it does not name are those of the app. Null when it is no theme. */
export function themeFrom(text: string): { name: string; theme: Theme } | null {
	const read = themeOf({ dataJson: text });
	if (!Object.keys(read.light).length && !Object.keys(read.dark).length) return null;
	const { name } = JSON.parse(text);
	return {
		name: typeof name === "string" ? name.trim().slice(0, 80) : "",
		theme: { light: { ...paletteOf(DEFAULT_THEME, "light"), ...read.light }, dark: { ...paletteOf(DEFAULT_THEME, "dark"), ...read.dark }, bubbles: read.bubbles, ...(read.appearance ? { appearance: read.appearance } : {}), ...(read.snippets?.length ? { snippets: read.snippets.map(snippet => ({ ...snippet, enabled: false })), snippetsEnabled: false } : {}) },
	};
}
const INK = "#141414";
const PAPER = "#ffffff";
/** Ids come from the engine, but they end up inside a selector. */
const safe = (id: string) => /^[\w-]+$/.test(id);
export const cssOf = (items: Pick<Item, "id" | "dataJson">[]): string =>
	items
		.filter(item => safe(item.id))
		.flatMap(item => {
			const theme = themeOf(item);
			return (["light", "dark"] as const).flatMap(mode => {
				const palette: Palette = theme[mode];
				const all = `[data-theme="${dressed(item.id, mode)}"]`;
				const own = Object.entries(palette).flatMap(([name, value]) => tokens[name].map(token => `--color-${token}:${value}`));
				const over = hueNames.filter(hue => palette[hue]).map(hue => `--color-on-${hue}:${contrast(palette[hue], INK) > contrast(palette[hue], PAPER) ? INK : PAPER}`);
				const main = ["--color-card:var(--color-sunken)", "--color-input-card:var(--color-field)"];
				const snippets = snippetRegions.flatMap(region => {
					const declarations = snippetStyle(theme.snippets ?? [], region, theme.snippetsEnabled === true);
					const part = region === "message-name" ? '[data-part="message-name"]' : '[data-part="prose"] > [data-part="theme-prose"]';
					return declarations ? [`:root${all}[data-custom-snippets] [data-part="messages"] ${part}{${declarations}}`] : [];
				});
				return [`${all}{${[`color-scheme:${mode}`, "--color-line-strong:color-mix(in srgb,var(--color-text) 25%,var(--color-main))", "--color-switch-off:var(--color-line-strong)", ...own, ...over].join(";")}}`, `${all} [data-region="main"]{${main.join(";")}}`, ...snippets];
			});
		})
		.join("\n");

function light(hex: string): number {
	const [r, g, b] = [1, 3, 5].map(at => parseInt(hex.slice(at, at + 2), 16) / 255).map(c => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
	return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function contrast(a: string, b: string): number {
	const [high, low] = [light(a), light(b)].sort((x, y) => y - x);
	return (high + 0.05) / (low + 0.05);
}
/** Pairs that are read as words on a ground, and are too close to each other. */
export const hardToRead = (palette: Palette): [string, string][] =>
	([["text-primary", "bg-main"], ["text-secondary", "bg-main"], ["text-secondary", "bg-sunken"], ["text-primary", "bg-chat"], ["text-secondary", "bg-chat"], ["accent-contrast", "accent"]] as [string, string][]).filter(([a, b]) => palette[a] && palette[b] && contrast(palette[a], palette[b]) < 4.5);
