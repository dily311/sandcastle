import { closeNewest } from "$/ui/overlays";

export const pages = ["home", "stories", "characters", "phone", "library", "world", "settings", "diagnostics"] as const;
export type Page = (typeof pages)[number];
export const settingsTabs = ["general", "theme", "about"] as const;
export type SettingsTab = (typeof settingsTabs)[number];
export type Route = { page: Exclude<Page, "settings"> } | { page: "settings"; tab?: SettingsTab } | { page: "story"; id: string };
export type Side = "left" | "right";

export function href(route: Route): string {
	if (route.page === "story") return `#/story/${encodeURIComponent(route.id)}`;
	if (route.page === "settings" && route.tab) return `#/settings/${route.tab}`;
	return route.page === "home" ? "#/" : `#/${route.page}`;
}
export function parse(hash: string): Route {
	const [name, id] = hash.replace(/^#\/?/, "").split("/");
	if (name === "story" && id) {
		try {
			return { page: "story", id: decodeURIComponent(id) };
		} catch {
			return { page: "home" };
		}
	}
	if (name === "settings") return { page: "settings", tab: settingsTabs.find(x => x === id) };
	return { page: pages.find(p => p === name) ?? "home" };
}

interface Entry {
	drawer?: Side;
	from?: string;
	/** How many of our pages and drawers lie below this one. */
	depth: number;
}
declare global {
	interface Window {
		/** Android's back button. Returns whether there was something to go back to. */
		sandcastleBack?: () => boolean;
	}
}

/** Pages and phone drawers share the browser history, so Android's back button closes a drawer first. */
export function createRouter() {
	const entry = (): Entry => ({ depth: 0, ...(history.state as Partial<Entry> | null) });
	const push = (next: Omit<Entry, "depth">, url?: string) => history.pushState({ ...next, depth: entry().depth + 1 }, "", url);
	const replace = (next: Omit<Entry, "depth">, url?: string) => history.replaceState({ ...next, depth: entry().depth }, "", url);
	let route = $state.raw(parse(location.hash));
	let drawer = $state<Side | null>(null);
	// A drawer does not survive a reload.
	if (entry().drawer) replace({});

	function sync() {
		route = parse(location.hash);
		drawer = entry().drawer ?? null;
	}
	window.addEventListener("popstate", sync);
	// The WebView would skip entries made by a swipe, because a swipe is not a press.
	window.sandcastleBack = () => {
		if (closeNewest()) return true;
		if (!entry().depth) return false;
		history.back();
		return true;
	};

	return {
		get route() {
			return route;
		},
		get drawer() {
			return drawer;
		},
		go(next: Route) {
			const url = href(next);
			// The drawer's entry becomes the new page, so back returns to the page below it.
			if (drawer || url === href(route)) replace({}, url);
			else push({ from: href(route) }, url);
			sync();
		},
		/** To the page above, without leaving a second copy of it in the history. */
		up(parent: Route) {
			if (entry().from === href(parent)) history.back();
			else {
				replace({}, href(parent));
				sync();
			}
		},
		openDrawer(side: Side) {
			if (drawer) replace({ drawer: side });
			else push({ drawer: side });
			drawer = side;
		},
		closeDrawer() {
			if (drawer) history.back();
		},
		destroy() {
			window.removeEventListener("popstate", sync);
			delete window.sandcastleBack;
		},
	};
}
export type Router = ReturnType<typeof createRouter>;
