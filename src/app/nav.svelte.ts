export type SettingsTab = "general" | "theme" | "chat" | "api" | "budget" | "plugins" | "library" | "prompts" | "activity" | "lint" | "log" | "preset";

export type Route =
	| { page: "scene"; storyId?: string }
	| { page: "character"; charId?: string; edit?: boolean }
	| { page: "persona"; personaId?: string }
	| { page: "lorebook"; bookId?: string }
	| { page: "images" }
	| { page: "settings"; tab?: SettingsTab; edit?: string };

export type Page = Route["page"];

const MAX = 100;

class Nav {
	stack = $state<Route[]>([{ page: "scene" }]);
	index = $state(0);

	get current(): Route {
		return this.stack[this.index];
	}
	get canBack() {
		return this.index > 0;
	}
	get canForward() {
		return this.index < this.stack.length - 1;
	}

	private guard: (() => Promise<boolean>) | null = null;
	setGuard(fn: () => Promise<boolean>) {
		this.guard = fn;
		return () => {
			if (this.guard === fn) this.guard = null;
		};
	}
	clearGuard() {
		this.guard = null;
	}
	private async leave() {
		if (!this.guard) return true;
		const ok = await this.guard();
		if (ok) this.guard = null;
		return ok;
	}

	async go(route: Route) {
		if (JSON.stringify(route) === JSON.stringify(this.current)) return;
		if (!(await this.leave())) return;
		const next = [...this.stack.slice(0, this.index + 1), route].slice(-MAX);
		this.stack = next;
		this.index = next.length - 1;
	}
	async replace(route: Route) {
		if (!(await this.leave())) return;
		this.stack[this.index] = route;
	}
	async back() {
		if (this.canBack && (await this.leave())) this.index--;
	}
	async forward() {
		if (this.canForward && (await this.leave())) this.index++;
	}
	reset(initial: Route = { page: "scene" }) {
		this.guard = null;
		this.stack = [initial];
		this.index = 0;
	}
}

export const nav = new Nav();

const LAST_KEY = "sandcastle.lastRoute";
const PAGES: Page[] = ["scene", "character", "persona", "lorebook", "images", "settings"];

export function restorable(r: Route): Route {
	const { edit: _e, ...rest } = r as Route & { edit?: unknown };
	return rest as Route;
}

export function saveLastRoute(r: Route) {
	try {
		localStorage.setItem(LAST_KEY, JSON.stringify(restorable(r)));
	} catch {
		// ignore storage failure
	}
}

export function lastRoute(): Route | null {
	try {
		const r = JSON.parse(localStorage.getItem(LAST_KEY) ?? "null") as Route | null;
		return r && PAGES.includes(r.page) ? restorable(r) : null;
	} catch {
		return null;
	}
}
