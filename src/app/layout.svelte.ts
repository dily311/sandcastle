import { NARROW, rem } from "$/ui/screen";
import type { Side } from "./router.svelte";

const KEY = "sandcastle.layout";
/** What stands at the right may be the panels or the phone. Each keeps a width of its own. */
export type Column = Side | "phone";
/** In rem. */
export const limits: Record<Column, { min: number; max: number; normal: number }> = { left: { min: 12.5, max: 28.75, normal: 14.75 }, right: { min: 18.75, max: 42.5, normal: 21.5 }, phone: { min: 21.25, max: 38.75, normal: 25.25 } };
/** The story between them never gets narrower. */
export const MAIN = 22.5;

interface Saved {
	open: Record<Side, boolean>;
	widths: Record<Column, number>;
	/** Panels of the right column, in the order the person gave them. */
	tabs: string[];
}

/** Column sizes belong to this window, so they are not synced settings. */
export function createLayout() {
	let saved: Partial<Saved> = {};
	try {
		saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
	} catch {
		localStorage.removeItem(KEY);
	}
	const clamp = (column: Column, value: unknown) => {
		const { min, max, normal } = limits[column];
		return typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, value)) : normal;
	};
	const open = $state({ left: saved.open?.left ?? true, right: saved.open?.right ?? true });
	const widths = $state({ left: clamp("left", saved.widths?.left), right: clamp("right", saved.widths?.right), phone: clamp("phone", saved.widths?.phone) });
	let total = $state(window.innerWidth / rem());
	const measure = () => (total = window.innerWidth / rem());
	window.addEventListener("resize", measure);
	let tabs = $state.raw<string[]>(Array.isArray(saved.tabs) ? saved.tabs : []);
	const query = window.matchMedia(NARROW);
	let narrow = $state(query.matches);
	const onchange = () => (narrow = query.matches);
	query.addEventListener("change", onchange);
	const viewport = window.visualViewport;
	/** On Android the keyboard covers the page instead of making it smaller. */
	const cover = () => {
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
	viewport?.addEventListener("resize", cover);
	const save = () => localStorage.setItem(KEY, JSON.stringify({ open, widths, tabs }));

	/** The widths as shown. In a small window they give way, the right one first, but what was chosen stays. */
	function fit(right: Exclude<Column, "left"> | null) {
		let over = (open.left ? widths.left : 0) + (right ? widths[right] : 0) + MAIN - total;
		const give = (column: Column) => {
			const less = Math.min(Math.max(0, over), widths[column] - limits[column].min);
			over -= less;
			return widths[column] - less;
		};
		const shown = right ? give(right) : 0;
		return { left: open.left ? give("left") : 0, right: shown };
	}

	return {
		open,
		widths,
		fit,
		/** As far as a column may grow beside what else is there. */
		most: (column: Column, others: number) => Math.max(limits[column].min, Math.min(limits[column].max, total - MAIN - others)),
		get narrow() {
			return narrow;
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
		resize(column: Column, value: number) {
			widths[column] = clamp(column, value);
		},
		save,
		destroy() {
			query.removeEventListener("change", onchange);
			viewport?.removeEventListener("resize", cover);
			window.removeEventListener("resize", measure);
		},
	};
}
export type Layout = ReturnType<typeof createLayout>;
