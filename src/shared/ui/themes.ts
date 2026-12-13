import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { grayScale } from "./grays";
import { accentValue } from "./accents";

const $_ = (key: string) => get(_)(key);

export type Mode = "light" | "dark";
export type ColorMap = Record<string, string>;
export interface ThemeColors {
	light: ColorMap;
	dark: ColorMap;
}

export const COLOR_VARS: { id: string; group: string; items: { name: string; label: string; hint?: string }[] }[] = [
	{
		id: "bg",
		get group() { return $_("palette.themeGroups.bg"); },
		items: [
			{ name: "--bg", get label() { return $_("palette.themeVars.bgLabel"); }, get hint() { return $_("palette.themeVars.bgHint"); } },
			{ name: "--surface-2", get label() { return $_("palette.themeVars.surface2Label"); }, get hint() { return $_("palette.themeVars.surface2Hint"); } },
			{ name: "--bg-sunken", get label() { return $_("palette.themeVars.bgSunkenLabel"); }, get hint() { return $_("palette.themeVars.bgSunkenHint"); } },
			{ name: "--surface", get label() { return $_("palette.themeVars.surfaceLabel"); } },
			{ name: "--surface-hover", get label() { return $_("palette.themeVars.surfaceHoverLabel"); } },
			{ name: "--surface-active", get label() { return $_("palette.themeVars.surfaceActiveLabel"); } },
		],
	},
	{
		id: "border",
		get group() { return $_("palette.themeGroups.border"); },
		items: [
			{ name: "--border", get label() { return $_("palette.themeVars.borderLabel"); } },
			{ name: "--border-strong", get label() { return $_("palette.themeVars.borderStrongLabel"); }, get hint() { return $_("palette.themeVars.borderStrongHint"); } },
		],
	},
	{
		id: "text",
		get group() { return $_("palette.themeGroups.text"); },
		items: [
			{ name: "--text", get label() { return $_("palette.themeVars.textLabel"); } },
			{ name: "--text-muted", get label() { return $_("palette.themeVars.textMutedLabel"); } },
			{ name: "--text-faint", get label() { return $_("palette.themeVars.textFaintLabel"); }, get hint() { return $_("palette.themeVars.textFaintHint"); } },
		],
	},
	{
		id: "accent",
		get group() { return $_("palette.themeGroups.accent"); },
		items: [
			{ name: "--accent", get label() { return $_("palette.themeVars.accentLabel"); }, get hint() { return $_("palette.themeVars.accentHint"); } },
			{ name: "--text-on-accent", get label() { return $_("palette.themeVars.textOnAccentLabel"); } },
		],
	},
];

export interface BuiltinTheme {
	id: string;
	name: string;
	colors: ThemeColors;
}

const empty: ThemeColors = { light: {}, dark: {} };

export const BUILTIN_THEMES: BuiltinTheme[] = [
	{ id: "default", get name() { return $_("palette.builtinThemes.default"); }, colors: empty },
	{
		id: "ink",
		get name() { return $_("palette.builtinThemes.ink"); },
		colors: {
			light: { "--bg": "#f7f5ee", "--surface-2": "#fbfaf4", "--bg-sunken": "#efece2", "--surface": "#fffdf7", "--surface-hover": "#efece2", "--surface-active": "#e7e3d6", "--border": "#e2ddcf", "--border-strong": "#cfc8b6", "--text": "#1b1c3a", "--text-muted": "#4f5070", "--text-faint": "#8b8ba3" },
			dark: { "--bg": "#14152b", "--surface-2": "#191a33", "--bg-sunken": "#0f1022", "--surface": "#1e1f3a", "--surface-hover": "#262848", "--surface-active": "#2e3054", "--border": "#2c2e4f", "--border-strong": "#3d4068", "--text": "#ecebf7", "--text-muted": "#aeb0cf", "--text-faint": "#71739a" },
		},
	},
	{
		id: "wine",
		get name() { return $_("palette.builtinThemes.wine"); },
		colors: {
			light: { "--bg": "#fbf3f4", "--surface-2": "#fdf7f8", "--bg-sunken": "#f4e7e9", "--surface": "#ffffff", "--surface-hover": "#f4e7e9", "--surface-active": "#ecd8dc", "--border": "#ead7db", "--border-strong": "#d9bcc2", "--text": "#3d1621", "--text-muted": "#7a4652", "--text-faint": "#ad8590", "--accent": "#a8324f" },
			dark: { "--bg": "#2a181e", "--surface-2": "#311c23", "--bg-sunken": "#211217", "--surface": "#3a222a", "--surface-hover": "#442830", "--surface-active": "#502f39", "--border": "#4a2b34", "--border-strong": "#64404b", "--text": "#f6e7eb", "--text-muted": "#d1aeb8", "--text-faint": "#94707b", "--accent": "#b8e06c", "--text-on-accent": "#24180c" },
		},
	},
	{
		id: "vibrowave",
		get name() { return $_("palette.builtinThemes.vibrowave"); },
		colors: {
			light: { "--bg": "#f6f2ff", "--surface-2": "#faf7ff", "--bg-sunken": "#ede6fd", "--surface": "#ffffff", "--surface-hover": "#ede6fd", "--surface-active": "#e1d6fb", "--border": "#e1d8f8", "--border-strong": "#c9b9f0", "--text": "#22164f", "--text-muted": "#5a4a91", "--text-faint": "#9586c4", "--accent": "#d6338f" },
			dark: { "--bg": "#100c2a", "--surface-2": "#15103a", "--bg-sunken": "#0b0820", "--surface": "#1b1548", "--surface-hover": "#241c5a", "--surface-active": "#2d236c", "--border": "#2a2160", "--border-strong": "#3f3385", "--text": "#f3ecff", "--text-muted": "#b9acec", "--text-faint": "#7d70b3", "--accent": "#f04aa5" },
		},
	},
	{
		id: "forest",
		get name() { return $_("palette.builtinThemes.forest"); },
		colors: {
			light: { "--bg": "#f3f6f1", "--surface-2": "#f8faf6", "--bg-sunken": "#e8eee4", "--surface": "#ffffff", "--surface-hover": "#e8eee4", "--surface-active": "#dce5d6", "--border": "#dbe3d5", "--border-strong": "#c1cdb9", "--text": "#16241a", "--text-muted": "#4b5f4f", "--text-faint": "#859686" },
			dark: { "--bg": "#111a14", "--surface-2": "#151f18", "--bg-sunken": "#0c140f", "--surface": "#1a261d", "--surface-hover": "#213025", "--surface-active": "#293a2d", "--border": "#263529", "--border-strong": "#3a4d3d", "--text": "#e7efe8", "--text-muted": "#a8bcaa", "--text-faint": "#6d806f" },
		},
	},
	{
		id: "contrast",
		get name() { return $_("palette.builtinThemes.contrast"); },
		colors: {
			light: { "--bg": "#ffffff", "--surface-2": "#ffffff", "--bg-sunken": "#f2f2f2", "--surface": "#ffffff", "--surface-hover": "#ebebeb", "--surface-active": "#dedede", "--border": "#8a8a8a", "--border-strong": "#3c3c3c", "--text": "#000000", "--text-muted": "#222222", "--text-faint": "#4a4a4a" },
			dark: { "--bg": "#000000", "--surface-2": "#000000", "--bg-sunken": "#0d0d0d", "--surface": "#0a0a0a", "--surface-hover": "#1f1f1f", "--surface-active": "#2e2e2e", "--border": "#7a7a7a", "--border-strong": "#c4c4c4", "--text": "#ffffff", "--text-muted": "#e6e6e6", "--text-faint": "#b5b5b5" },
		},
	},
];

export const builtinId = (key: string) => (key.startsWith("builtin:") ? key.slice(8) : null);

export function defaultColors(mode: Mode, grayTone: string, accentId: string): ColorMap {
	const g = grayScale(grayTone, mode === "dark");
	const dark = mode === "dark";
	return {
		"--bg": g[0],
		"--surface-2": g[1],
		"--bg-sunken": dark ? mix(g[0], "#000000", 0.3) : g[2],
		"--surface": dark ? g[1] : "#ffffff",
		"--surface-hover": g[2],
		"--surface-active": g[3],
		"--border": g[4],
		"--border-strong": g[6],
		"--text": g[11],
		"--text-muted": g[10],
		"--text-faint": g[8],
		"--accent": accentValue(accentId, dark),
		"--text-on-accent": dark ? "#0d1716" : "#ffffff",
	};
}

export function colorsToCss(colors: ThemeColors): string {
	const block = (mode: Mode) => {
		const entries = Object.entries(colors[mode] ?? {}).filter(([k, v]) => k.startsWith("--") && v.trim() && k !== "--accent");
		return entries.length ? `:root[data-theme="${mode}"] {\n${entries.map(([k, v]) => `\t${k}: ${v};`).join("\n")}\n}` : "";
	};
	return [block("light"), block("dark")].filter(Boolean).join("\n");
}

const LEGACY_MAP: [string, string[]][] = [
	["--bg", ["--sidebar-bg", "--background-secondary"]],
	["--surface-2", ["--background-primary"]],
	["--bg-sunken", ["--background-secondary", "--track-bg-color"]],
	["--surface", ["--card-bg", "--assistant-bubble-bg", "--background-primary"]],
	["--surface-hover", ["--card-hover-bg", "--nav-bg-hover", "--icon-hover-bg"]],
	["--surface-active", ["--nav-bg-active"]],
	["--border", ["--border-color", "--card-border-color"]],
	["--border-strong", ["--border-strong-color"]],
	["--text", ["--text-color", "--input-color"]],
	["--text-muted", ["--text-muted", "--nav-text"]],
	["--text-faint", ["--text-faint"]],
	["--accent", ["--accent-color", "--text-accent"]],
	["--bubble-ai", ["--assistant-bubble-bg"]],
];

function legacyDecls(css: string): Record<Mode, Record<string, string>> {
	const out: Record<Mode, Record<string, string>> = { light: {}, dark: {} };
	const clean = css.replace(/\/\*[\s\S]*?\*\//g, "");
	for (const m of clean.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
		const sel = m[1].trim();
		const modes: Mode[] = /theme-dark|\[data-theme="?dark/.test(sel) ? ["dark"] : /theme-light|\[data-theme="?light/.test(sel) ? ["light"] : /^(body|:root|html)$/.test(sel) ? ["light", "dark"] : [];
		for (const d of m[2].matchAll(/(--[\w-]+)\s*:\s*([^;]+);?/g)) {
			for (const mode of modes) if (!(mode === "dark" && modes.length === 2 && out.dark[d[1]])) out[mode][d[1]] = d[2].trim();
		}
	}
	return out;
}

function resolveVar(value: string, decls: Record<string, string>, depth = 0): string {
	if (depth > 8) return value;
	return value.replace(/var\(\s*(--[\w-]+)\s*(?:,\s*([^)]+))?\)/g, (all, name: string, fb?: string) => {
		const v = decls[name] ?? fb;
		return v ? resolveVar(v.trim(), decls, depth + 1) : all;
	});
}

export function legacyColors(css: string): ThemeColors {
	const decls = legacyDecls(css ?? "");
	const pick = (mode: Mode): ColorMap => {
		const d = mode === "dark" ? decls.dark : decls.light;
		const out: ColorMap = {};
		for (const [to, from] of LEGACY_MAP) {
			const key = from.find((f) => d[f]?.trim());
			if (!key) continue;
			const v = resolveVar(d[key], d);
			if (!/var\(/.test(v)) out[to] = v;
		}
		return out;
	};
	return { light: pick("light"), dark: pick("dark") };
}

export function withLegacy(colors: ThemeColors, css: string): ThemeColors {
	const legacy = legacyColors(css);
	return { light: { ...legacy.light, ...(colors.light ?? {}) }, dark: { ...legacy.dark, ...(colors.dark ?? {}) } };
}

function mix(a: string, b: string, t: number) {
	const p = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
	const [x, y] = [p(a), p(b)];
	return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("");
}
