import { ORDERS, type Order } from "./music";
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
export const limits = { left: { min: 200, max: 420, normal: 244 }, right: { min: 280, max: 560, normal: 340 } };

interface Saved {
	open: Record<Side, boolean>;
	width: Record<Side, number>;
	/** Panels of the right column, in the order the person gave them. */
	tabs: string[];
	/** Where the person put the small video of YouTube. Null leaves it at its corner. */
	dock: Spot | null;
	/** Whether the list of the music player is open, and how it is arranged. */
	player: { listed: boolean; order: Order; pinned?: boolean };
}
export interface Spot {
	x: number;
	y: number;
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
	let tabs = $state.raw<string[]>(Array.isArray(saved.tabs) ? saved.tabs : []);
	const put = saved.dock;
	let dock = $state.raw<Spot | null>(put && Number.isFinite(put.x) && Number.isFinite(put.y) ? { x: put.x, y: put.y } : null);
	const player = $state({ listed: saved.player?.listed === true, order: ORDERS.find(one => one === saved.player?.order) ?? "none", ...(saved.player?.pinned === true ? { pinned: true } : {}) });
	const query = window.matchMedia("(max-width: 900px)");
	let narrow = $state(query.matches);
	const onchange = () => (narrow = query.matches);
	query.addEventListener("change", onchange);
	const viewport = window.visualViewport;
	/** On Android the keyboard covers the page instead of making it smaller. */
	const fit = () => {
		const covered = Math.round(window.innerHeight - viewport!.height * viewport!.scale);
		const { style } = document.documentElement;
		if (covered > 60) {
			style.setProperty("--keyboard", `${covered}px`);
			style.setProperty("--safe-bottom", "0px");
			window.scrollTo(0, 0);
		} else {
			style.removeProperty("--keyboard");
			style.removeProperty("--safe-bottom");
		}
	};
	viewport?.addEventListener("resize", fit);
	const save = () => localStorage.setItem(KEY, JSON.stringify({ open, width, tabs, dock, player }));

	return {
		open,
		width,
		get narrow() {
			return narrow;
		},
		player,
		setPlayer(to: Partial<Saved["player"]>) {
			Object.assign(player, to);
			save();
		},
		get dock() {
			return dock;
		},
		moveDock(to: Spot | null) {
			dock = to;
			save();
		},
		get tabs() {
			return tabs;
		},
		sortTabs(next: string[]) {
			tabs = next;
			save();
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
			viewport?.removeEventListener("resize", fit);
		},
	};
}
export type Layout = ReturnType<typeof createLayout>;
