import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";

/** Every color a theme decides, grouped as people look for them. */
export const colorGroups = {
	grounds: ["bg-app", "bg-sidebar", "bg-main", "bg-chat", "bg-sunken", "bg-hover", "bg-active"],
	text: ["text-primary", "text-secondary"],
	accent: ["accent", "accent-soft", "accent-contrast"],
	hues: ["red", "pink", "orange", "yellow", "green", "sky", "blue", "purple"].flatMap(hue => [hue, `${hue}-soft`]),
} as const;
export const colorNames: string[] = Object.values(colorGroups).flat();
export type Palette = Record<string, string>;
export interface Theme {
	light: Palette;
	dark: Palette;
	/** Talks look like a messenger. */
	bubbles: boolean;
}
const HEX = /^#[0-9a-f]{6}$/i;
const clean = (raw: unknown): Palette => Object.fromEntries(Object.entries(raw && typeof raw === "object" ? raw : {}).filter(([name, value]) => colorNames.includes(name) && typeof value === "string" && HEX.test(value)));
export function themeOf(item: Pick<Item, "dataJson">): Theme {
	try {
		const { light, dark, bubbles } = JSON.parse(item.dataJson);
		return { light: clean(light), dark: clean(dark), bubbles: bubbles === true };
	} catch {
		return { light: {}, dark: {}, bubbles: false };
	}
}
/** What a theme looks like right now, to start a new one from. */
export function paletteOf(theme: string, mode: "light" | "dark"): Palette {
	const probe = document.createElement("div");
	Object.assign(probe.dataset, { theme, mode });
	document.body.append(probe);
	const style = getComputedStyle(probe);
	const colors = Object.fromEntries(colorNames.map(name => [name, style.getPropertyValue(`--${name}`).trim()]));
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
		theme: { light: { ...paletteOf("sketchbook", "light"), ...read.light }, dark: { ...paletteOf("sketchbook", "dark"), ...read.dark }, bubbles: read.bubbles },
	};
}
/** Ids come from the engine, but they end up inside a selector. */
const safe = (id: string) => /^[\w-]+$/.test(id);
export const cssOf = (items: Pick<Item, "id" | "dataJson">[]): string =>
	items
		.filter(item => safe(item.id))
		.flatMap(item => {
			const theme = themeOf(item);
			return (["light", "dark"] as const).map(mode => {
				const own = Object.entries({ "bg-chat": "var(--bg-main)", ...theme[mode] }).map(([name, value]) => `--${name}:${value}`);
				return `[data-theme="${item.id}"][data-mode="${mode}"]{${[...own, "--mood-ink:#141414", "--focus-ring:var(--accent)", "--disabled-opacity:0.5", "--overlay:rgba(0,0,0,0.5)"].join(";")}}`;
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
