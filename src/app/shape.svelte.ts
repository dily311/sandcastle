import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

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
		items: (pickMany?: () => void): MenuItem[] => [
			{ label: t("shape.cards"), checked: now.layout === "cards", run: () => set({ layout: "cards" }) },
			{ label: t("shape.list"), checked: now.layout === "list", run: () => set({ layout: "list" }) },
			...(now.layout === "cards" ? [{ label: t("shape.size"), separated: true, items: (Object.keys(sizes) as Size[]).map(size => ({ label: t(`shape.${size}`), checked: now.size === size, run: () => set({ size }) })) }] : []),
			{ label: t(now.words ? "shape.hideWords" : "shape.showWords"), separated: now.layout === "list", run: () => set({ words: !now.words }) },
			...(pickMany ? [{ label: t("shape.pickMany"), icon: "checks" as const, separated: true, run: pickMany }] : []),
		],
	};
}
