// 사용자가 고를 수 있는 강조색 (Radix Colors 기반 — 밝은 화면: 9단계, 어두운 화면: 11단계). 팔레트 밖의 색은 #rrggbb로 직접 고른다 (5-E-14).
// 밝은/어두운 테마에서 대비가 맞게 각각 값을 둔다.
import { get } from "svelte/store";
import { _ } from "svelte-i18n";

const t = (key: string) => get(_)(key);

export interface Accent {
	id: string;
	label: string;
	light: string;
	dark: string;
}

export const ACCENTS: Accent[] = [
	{ id: "seaglass", get label() { return t("palette.accents.seaglass"); }, light: "#12a594", dark: "#0bd8b6" }, // Teal
	{ id: "sunset", get label() { return t("palette.accents.sunset"); }, light: "#e54d2e", dark: "#ff977d" }, // Tomato
	{ id: "lavender", get label() { return t("palette.accents.lavender"); }, light: "#6e56cf", dark: "#baa7ff" }, // Violet
	{ id: "rose", get label() { return t("palette.accents.rose"); }, light: "#e93d82", dark: "#ff92ad" }, // Crimson
	{ id: "sky", get label() { return t("palette.accents.sky"); }, light: "#0090ff", dark: "#70b8ff" }, // Blue
	{ id: "moss", get label() { return t("palette.accents.moss"); }, light: "#46a758", dark: "#71d083" }, // Grass
	{ id: "sand", get label() { return t("palette.accents.sand"); }, light: "#978365", dark: "#cbb99f" }, // Gold
	{ id: "slate", get label() { return t("palette.accents.slate"); }, light: "#60646c", dark: "#b0b4ba" }, // Slate
];

export const DEFAULT_ACCENT = ACCENTS[0].id;

export const isHexColor = (v: string | null | undefined): v is string => !!v && /^#[0-9a-f]{6}$/i.test(v);

/** 팔레트 id면 화면 모드에 맞는 색, #rrggbb면 그대로 */
export function accentValue(id: string, dark: boolean): string {
	if (isHexColor(id)) return id;
	const a = ACCENTS.find((x) => x.id === id) ?? ACCENTS[0];
	return dark ? a.dark : a.light;
}
