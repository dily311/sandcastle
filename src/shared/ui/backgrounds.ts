import { get } from "svelte/store";
import { _ } from "svelte-i18n";

const $_ = (key: string) => get(_)(key);

export interface GradientPreset {
	id: string;
	name: string;
	angle: number;
	stops: string[];
}

export const GRADIENTS: GradientPreset[] = [
	{ id: "dusk", get name() { return $_("palette.gradients.dusk"); }, angle: 135, stops: ["#5b4bdb", "#8f6fe0", "#c7a3e8"] },
	{ id: "sky", get name() { return $_("palette.gradients.sky"); }, angle: 135, stops: ["#8db8f2", "#a9c4ee", "#d8c9e9"] },
	{ id: "aurora", get name() { return $_("palette.gradients.aurora"); }, angle: 135, stops: ["#4f7fdc", "#7aa8d8", "#9fd6c2"] },
	{ id: "pastel", get name() { return $_("palette.gradients.pastel"); }, angle: 135, stops: ["#a8d8ea", "#c9b6e4", "#f5c6d6"] },
	{ id: "peach", get name() { return $_("palette.gradients.peach"); }, angle: 135, stops: ["#ffd3a5", "#fd9c8b", "#f38fb1"] },
	{ id: "mint", get name() { return $_("palette.gradients.mint"); }, angle: 135, stops: ["#d4fc79", "#96e6a1", "#84d3c4"] },
	{ id: "ocean", get name() { return $_("palette.gradients.ocean"); }, angle: 160, stops: ["#0f2b4c", "#1f5f8b", "#5aa9c7"] },
	{ id: "night", get name() { return $_("palette.gradients.night"); }, angle: 160, stops: ["#0b0f1f", "#1b2240", "#3a2f5b"] },
	{ id: "rose", get name() { return $_("palette.gradients.rose"); }, angle: 135, stops: ["#5a1832", "#a83b5c", "#e8a0a8"] },
	{ id: "forest", get name() { return $_("palette.gradients.forest"); }, angle: 160, stops: ["#13241a", "#2f5a3a", "#8cbf88"] },
	{ id: "sand", get name() { return $_("palette.gradients.sand"); }, angle: 135, stops: ["#efe6d6", "#e2cfae", "#c9a87c"] },
	{ id: "mono", get name() { return $_("palette.gradients.mono"); }, angle: 160, stops: ["#1a1a1a", "#3a3a3a", "#6b6b6b"] },
];

export const presetId = (value: string | null | undefined) => (value?.startsWith("preset:") ? value.slice(7) : null);
export const gradientOf = (value: string | null | undefined) => GRADIENTS.find((g) => g.id === presetId(value)) ?? null;

export function gradientCss(g: GradientPreset): string {
	return `linear-gradient(${g.angle}deg, ${g.stops.join(", ")})`;
}
