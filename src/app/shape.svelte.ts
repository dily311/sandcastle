import { t } from "$/i18n/index.svelte";
import type { Setting } from "$/ui/OptionsPanel.svelte";

const KEY = "sandcastle.shapes";
/** The narrowest a card gets, in pixels. */
const sizes = { small: 128, medium: 168, large: 248 } as const;
type Size = keyof typeof sizes;
export interface Shape {
	layout: "cards" | "list";
	size: Size;
	/** The words under a name. */
	words: boolean;
}
const read = (): Record<string, Partial<Shape>> => {
	try {
		const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		return saved && typeof saved === "object" ? saved : {};
	} catch {
		return {};
	}
};
/** How one list is laid out. Remembered on this device. */
export function createShape(list: string, first: Shape["layout"]) {
	const saved = read()[list] ?? {};
	let now = $state.raw<Shape>({ layout: saved.layout === "cards" || saved.layout === "list" ? saved.layout : first, size: saved.size && saved.size in sizes ? saved.size : "medium", words: saved.words !== false });
	const set = (change: Partial<Shape>) => {
		now = { ...now, ...change };
		localStorage.setItem(KEY, JSON.stringify({ ...read(), [list]: now }));
	};
	return {
		get now() {
			return now;
		},
		/** For the grid the cards stand in. */
		get tile() {
			return now.layout === "cards" && now.size !== "medium" ? `${sizes[now.size]}px` : null;
		},
		flip: () => set({ layout: now.layout === "cards" ? "list" : "cards" }),
		get settings(): Setting[] {
			return [
				{ id: "words", icon: "eye", label: t("shape.words"), choices: [true, false].map(words => ({ label: t(words ? "shape.showWords" : "shape.hideWords"), checked: now.words === words, pick: () => set({ words }) })) },
				...(now.layout === "cards" ? [{ id: "size", icon: "grid" as const, label: t("shape.size"), choices: (Object.keys(sizes) as Size[]).map(size => ({ label: t(`shape.${size}`), checked: now.size === size, pick: () => set({ size }) })) }] : []),
			];
		},
	};
}
