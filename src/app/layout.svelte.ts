import type { Side } from "./router.svelte";

const KEY = "sandcastle.layout";
/** How much larger than normal a rem is. Measured, because Android's text size setting changes
 *  what the root font size reads as, but not the length of a rem. */
export function textScale() {
	const probe = document.createElement("div");
	probe.style.cssText = "position: absolute; visibility: hidden; width: 100rem";
	document.body.append(probe);
	const width = probe.offsetWidth;
	probe.remove();
	return width ? width / 1600 : 1;
}
/** Widths are pixels at the normal text size. */
export const limits = { left: { min: 220, max: 420, normal: 272 }, right: { min: 280, max: 560, normal: 340 } };

interface Saved {
	open: Record<Side, boolean>;
	width: Record<Side, number>;
}

/** Column sizes belong to this window, so they are not synced settings. */
export function createLayout() {
	let saved: Partial<Saved> = {};
	try {
		saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
	} catch {
		localStorage.removeItem(KEY);
	}
	const clamp = (side: Side, value: unknown) => {
		const { min, max, normal } = limits[side];
		return typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : normal;
	};
	const open = $state({ left: saved.open?.left ?? true, right: saved.open?.right ?? true });
	const width = $state({ left: clamp("left", saved.width?.left), right: clamp("right", saved.width?.right) });
	const query = window.matchMedia("(max-width: 900px)");
	let narrow = $state(query.matches);
	const onchange = () => (narrow = query.matches);
	query.addEventListener("change", onchange);
	const save = () => localStorage.setItem(KEY, JSON.stringify({ open, width }));

	return {
		open,
		width,
		get narrow() {
			return narrow;
		},
		toggle(side: Side) {
			open[side] = !open[side];
			save();
		},
		resize(side: Side, value: number) {
			width[side] = clamp(side, value);
			save();
		},
		destroy() {
			query.removeEventListener("change", onchange);
		},
	};
}
export type Layout = ReturnType<typeof createLayout>;
