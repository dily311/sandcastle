import { untrack, type Component } from "svelte";
import { layout } from "./layout.svelte";

export interface PanelTab {
	id: string;
	label: string;
	icon: Component;
}

const OPEN_KEY = "sc.panel.open";
const ORDER_KEY = "sc.panel.order:";

export function tabSetKey(tabs: { id: string }[]): string {
	return tabs.map((t) => t.id).sort().join(",");
}

export function applyOrder<T extends { id: string }>(tabs: T[], order: string[] | null): T[] {
	if (!order?.length) return tabs;
	const rank = new Map(order.map((id, i) => [id, i]));
	return [...tabs].sort((a, b) => (rank.get(a.id) ?? order.length + tabs.indexOf(a)) - (rank.get(b.id) ?? order.length + tabs.indexOf(b)));
}

export function moveId(ids: string[], from: string, to: string): string[] {
	const i = ids.indexOf(from);
	const j = ids.indexOf(to);
	if (i < 0 || j < 0 || i === j) return ids;
	const out = [...ids];
	out.splice(i, 1);
	out.splice(j, 0, from);
	return out;
}

function loadOrder(key: string): string[] | null {
	try {
		const raw = localStorage.getItem(ORDER_KEY + key);
		const v = raw ? JSON.parse(raw) : null;
		return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : null;
	} catch {
		return null;
	}
}

const WIDTH_KEY = "sc.panel.width";
export const PANEL_MIN = 260;
export const PANEL_MAX = 560;

function loadWidth(): number {
	try {
		const n = Number(localStorage.getItem(WIDTH_KEY));
		return n >= PANEL_MIN && n <= PANEL_MAX ? n : 300;
	} catch {
		return 300;
	}
}

function loadOpen(): boolean {
	try {
		return localStorage.getItem(OPEN_KEY) !== "0";
	} catch {
		return true;
	}
}

class Panel {
	tabs = $state<PanelTab[]>([]);
	plugins = $state<PanelTab[]>([]);
	tab = $state("");
	get allTabs(): PanelTab[] {
		return this.tabs.length ? [...this.tabs, ...this.plugins] : [];
	}
	private pinned = $state(loadOpen());
	private sheet = $state(false);
	get open() {
		return layout.narrow ? this.sheet : this.pinned;
	}
	width = $state(loadWidth());

	constructor() {
		this.applyWidth();
	}
	setWidth(w: number, save = false) {
		this.width = Math.round(Math.min(PANEL_MAX, Math.max(PANEL_MIN, w)));
		this.applyWidth();
		if (save) {
			try {
				localStorage.setItem(WIDTH_KEY, String(this.width));
			} catch {
				// ignore storage failure
			}
		}
	}
	private applyWidth() {
		if (typeof document !== "undefined") document.documentElement.style.setProperty("--panel-width", `${this.width}px`);
	}

	get available() {
		return this.tabs.length > 0;
	}

	private owner = 0;

	register(tabs: PanelTab[], initial = tabs[0]?.id ?? "") {
		const me = ++this.owner;
		this.tabs = applyOrder(tabs, loadOrder(tabSetKey(tabs)));
		untrack(() => {
			if (!tabs.some((t) => t.id === this.tab) && !this.plugins.some((t) => t.id === this.tab)) this.tab = initial;
		});
		return () => {
			if (this.owner === me) this.tabs = [];
		};
	}

	private dragging: string | null = null;

	tabDrag(id: string) {
		return {
			draggable: true,
			ondragstart: (e: DragEvent) => {
				this.dragging = id;
				e.dataTransfer?.setData("text/plain", id);
				if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
			},
			ondragover: (e: DragEvent) => {
				if (this.dragging && this.dragging !== id) e.preventDefault();
			},
			ondrop: (e: DragEvent) => {
				e.preventDefault();
				if (this.dragging) this.moveTab(this.dragging, id);
				this.dragging = null;
			},
			ondragend: () => (this.dragging = null),
			onkeydown: (e: KeyboardEvent) => {
				if (!e.altKey || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
				e.preventDefault();
				e.stopPropagation();
				const ids = this.tabs.map((t) => t.id);
				const target = ids[ids.indexOf(id) + (e.key === "ArrowLeft" ? -1 : 1)];
				if (target) this.moveTab(id, target);
			},
		};
	}

	moveTab(from: string, to: string) {
		const ids = moveId(
			this.tabs.map((t) => t.id),
			from,
			to,
		);
		this.tabs = applyOrder(this.tabs, ids);
		try {
			localStorage.setItem(ORDER_KEY + tabSetKey(this.tabs), JSON.stringify(ids));
		} catch {
			// ignore storage failure
		}
	}

	toggle() {
		if (layout.narrow) {
			this.sheet = !this.sheet;
			return;
		}
		this.pinned = !this.pinned;
		try {
			localStorage.setItem(OPEN_KEY, this.pinned ? "1" : "0");
		} catch {
			// ignore storage failure
		}
	}
	show(tab: string) {
		this.tab = tab;
		if (!this.open) this.toggle();
	}
	closeSheet() {
		this.sheet = false;
	}
}

export const panel = new Panel();
