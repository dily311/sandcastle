import { get } from "svelte/store";
import { _ } from "svelte-i18n";

const $_ = (key: string) => get(_)(key);

export interface Accent {
	id: string;
	label: string;
	light: string;
	dark: string;
}

export const ACCENTS: Accent[] = [
	{ id: "seaglass", get label() { return $_("palette.accents.seaglass"); }, light: "#12a594", dark: "#0bd8b6" },
	{ id: "sunset", get label() { return $_("palette.accents.sunset"); }, light: "#e54d2e", dark: "#ff977d" },
	{ id: "lavender", get label() { return $_("palette.accents.lavender"); }, light: "#6e56cf", dark: "#baa7ff" },
	{ id: "rose", get label() { return $_("palette.accents.rose"); }, light: "#e93d82", dark: "#ff92ad" },
	{ id: "sky", get label() { return $_("palette.accents.sky"); }, light: "#0090ff", dark: "#70b8ff" },
	{ id: "moss", get label() { return $_("palette.accents.moss"); }, light: "#46a758", dark: "#71d083" },
	{ id: "sand", get label() { return $_("palette.accents.sand"); }, light: "#978365", dark: "#cbb99f" },
	{ id: "slate", get label() { return $_("palette.accents.slate"); }, light: "#60646c", dark: "#b0b4ba" },
];

export const DEFAULT_ACCENT = ACCENTS[0].id;

export const isHexColor = (v: string | null | undefined): v is string => !!v && /^#[0-9a-f]{6}$/i.test(v);

export function accentValue(id: string, dark: boolean): string {
	if (isHexColor(id)) return id;
	const a = ACCENTS.find((x) => x.id === id) ?? ACCENTS[0];
	return dark ? a.dark : a.light;
}
