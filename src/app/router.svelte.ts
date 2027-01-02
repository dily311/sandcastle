import { closeNewest } from "$/ui/overlays";

export const pages = ["home", "stories", "characters", "phone", "library", "world", "personas", "settings"] as const;
export type Page = (typeof pages)[number];
export const settingsTabs = ["general", "theme", "keys", "shimeji", "providers", "presets", "regex", "budget", "chat", "cards", "status", "quick", "styles", "music", "phone", "stickers", "sync", "link", "data"] as const;
export type SettingsTab = (typeof settingsTabs)[number];
type PeoplePage = "characters" | "personas" | "library" | "world";
export type SettingsRoute = { page: "settings"; tab?: SettingsTab; item?: string };
/** What the page itself can show. The settings open over it. */
export type PageRoute = { page: Exclude<Page, "settings" | PeoplePage> } | { page: PeoplePage; id?: string; edit?: boolean } | { page: "story"; id: string };
export type Route = PageRoute | SettingsRoute;
export type Side = "left" | "right";

/** Lists that open from a line of another section, and are not in the index themselves. */
export const insideOf: Partial<Record<SettingsTab, SettingsTab>> = { status: "chat", quick: "chat", regex: "chat", cards: "chat", styles: "chat", stickers: "phone" };
/** Where the themes are managed, below the section that wears one. */
export const GALLERY = "gallery";
/** Where custom and Google Fonts are managed, below the theme section. */
export const FONTS = "fonts";
/** What was deleted, below the section about data. */
export const TRASH = "trash";
/** The part about memory of the section about chats. */
export const MEMORY = "memory";
/** Names of parts of a section, which are no pages of their own. */
export const partsOf = [MEMORY];
/** The page a page was opened from. */
export function parentOf(route: Route): Route | null {
	if ((route.page === "characters" || route.page === "personas" || route.page === "library" || route.page === "world") && route.id) return route.edit ? { page: route.page, id: route.id } : { page: route.page };
	if (route.page !== "settings" || !route.tab) return null;
	if (route.tab === "theme" && route.item && route.item !== GALLERY && route.item !== FONTS) return { page: "settings", tab: "theme", item: GALLERY };
	return route.item && !partsOf.includes(route.item) ? { page: "settings", tab: route.tab } : { page: "settings", tab: insideOf[route.tab] };
}

export function href(route: Route): string {
	if (route.page === "story") return `#/story/${encodeURIComponent(route.id)}`;
	if ((route.page === "characters" || route.page === "personas" || route.page === "library" || route.page === "world") && route.id) return `#/${route.page}/${encodeURIComponent(route.id)}${route.edit ? "/edit" : ""}`;
	if (route.page === "settings" && route.tab) return `#/settings/${route.tab}${route.item ? `/${encodeURIComponent(route.item)}` : ""}`;
	return route.page === "home" ? "#/" : `#/${route.page}`;
}
export function parse(hash: string): Route {
	const [name, id, item] = hash
		.replace(/^#\/?/, "")
		.split("/")
		.map(part => {
			try {
				return decodeURIComponent(part);
			} catch {
				return "";
			}
		});
	if (name === "story" && id) return { page: "story", id };
	if (name === "characters" || name === "personas" || name === "library" || name === "world") return { page: name, id: id || undefined, ...(item === "edit" && { edit: true }) };
	if (name === "settings") return { page: "settings", tab: settingsTabs.find(x => x === id), item: item || undefined };
	const plain = pages.filter((p): p is Exclude<Page, "settings" | PeoplePage> => p !== "settings" && p !== "characters" && p !== "personas" && p !== "library" && p !== "world");
	return { page: plain.find(p => p === name) ?? "home" };
}

interface Entry {
	drawer?: Side;
	from?: string;
	/** With the settings open: the page behind them, and how deep it lies. A typed address has no depth to go back to. */
	under?: string;
	base?: number;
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
	/** Where we are among our own pages, and the farthest one that is still ahead. */
	let at = $state(entry().depth);
	let top = $state(entry().depth);
	const push = (next: Omit<Entry, "depth">, url?: string) => {
		history.pushState({ ...next, depth: entry().depth + 1 }, "", url);
		at = top = entry().depth;
	};
	const replace = (next: Omit<Entry, "depth">, url?: string) => history.replaceState({ ...next, depth: entry().depth }, "", url);
	let route = $state.raw(parse(location.hash));
	const HOME: PageRoute = { page: "home" };
	const behind = (): PageRoute => {
		const under = parse(entry().under ?? "");
		return under.page === "settings" ? HOME : under;
	};
	let page = $state.raw<PageRoute>(route.page === "settings" ? behind() : route);
	/** The section that was open when the settings were last closed. */
	let last: SettingsTab | undefined;
	/** Going back past several entries takes a moment. What is asked for meanwhile waits, or it would be undone. */
	let leaving = false;
	let waiting: (() => void) | null = null;
	const later = (work: () => void) => (leaving ? void (waiting = work) : work());
	let drawer = $state<Side | null>(null);
	// A drawer does not survive a reload.
	if (entry().drawer || !history.state) replace({});

	function sync() {
		const before = route;
		route = parse(location.hash);
		drawer = entry().drawer ?? null;
		// An address that was typed leaves nothing ahead of it.
		if (!history.state) {
			replace(route.page === "settings" ? { under: href(page) } : {});
			top = 0;
		}
		const next = route.page === "settings" ? behind() : route;
		// The same page goes on as it was.
		if (href(next) !== href(page)) page = next;
		if (before.page === "settings" && route.page !== "settings") last = before.tab;
		leaving = false;
		const asked = waiting;
		waiting = null;
		asked?.();
		at = entry().depth;
		top = Math.max(top, at);
	}
	window.addEventListener("popstate", sync);
	// The WebView would skip entries made by a swipe, because a swipe is not a press.
	window.sandcastleBack = () => {
		if (closeNewest()) return true;
		if (!entry().depth) return false;
		history.back();
		return true;
	};

	const kept = () => {
		const { under, base } = entry();
		return { under, base };
	};

	return {
		get route() {
			return route;
		},
		/** What stands on the page, also while the settings are open over it. */
		get page() {
			return page;
		},
		get settings() {
			return route.page === "settings" ? route : null;
		},
		/** The section that was looked at last. */
		get lastSettings() {
			return last;
		},
		/** Back to the page behind the settings, past everything that was opened in them. */
		closeSettings() {
			if (route.page !== "settings") return;
			const { base, depth } = entry();
			if (base === undefined) {
				replace({}, href(page));
				sync();
				return;
			}
			last = route.tab;
			route = page;
			top = 0;
			leaving = true;
			history.go(base - depth);
		},
		get drawer() {
			return drawer;
		},
		get canBack() {
			return at > 0;
		},
		get canForward() {
			return at < top;
		},
		back: () => void window.sandcastleBack?.(),
		forward: () => history.forward(),
		go(next: Route) {
			later(() => {
				const url = href(next);
				const { depth } = entry();
				const over = next.page !== "settings" ? {} : route.page === "settings" ? kept() : { under: href(page), base: drawer ? depth - 1 : depth };
				// The drawer's entry becomes the new page, so back returns to the page below it.
				if (drawer || url === href(route)) replace(over, url);
				else push({ from: href(route), ...over }, url);
				sync();
			});
		},
		/** Swaps the current page, for a step nobody should go back to. */
		replace(next: Route) {
			later(() => {
				replace({ from: entry().from, ...kept() }, href(next));
				sync();
			});
		},
		/** To the page above, without leaving a second copy of it in the history. */
		up(parent: Route) {
			later(() => {
				if (entry().from === href(parent)) history.back();
				else {
					replace(kept(), href(parent));
					sync();
				}
			});
		},
		openDrawer(side: Side) {
			later(() => {
				if (drawer) replace({ drawer: side });
				else push({ drawer: side });
				drawer = side;
			});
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
