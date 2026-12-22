export const pages = ["home", "stories", "characters", "phone", "library", "world", "settings", "diagnostics"] as const;
export type Page = (typeof pages)[number];
export type Route = { page: Page } | { page: "story"; id: string };
export type Side = "left" | "right";

export function href(route: Route): string {
	if (route.page === "story") return `#/story/${encodeURIComponent(route.id)}`;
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
	return { page: pages.find(p => p === name) ?? "home" };
}

/** Pages and phone drawers share the browser history, so Android's back button closes a drawer first. */
export function createRouter() {
	let route = $state.raw(parse(location.hash));
	let drawer = $state<Side | null>(null);
	// A drawer does not survive a reload.
	if (history.state?.drawer) history.replaceState(null, "");

	function sync() {
		route = parse(location.hash);
		drawer = (history.state as { drawer?: Side } | null)?.drawer ?? null;
	}
	window.addEventListener("popstate", sync);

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
			if (drawer || url === href(route)) history.replaceState(null, "", url);
			else history.pushState(null, "", url);
			sync();
		},
		openDrawer(side: Side) {
			if (drawer) history.replaceState({ drawer: side }, "");
			else history.pushState({ drawer: side }, "");
			drawer = side;
		},
		closeDrawer() {
			if (drawer) history.back();
		},
		destroy() {
			window.removeEventListener("popstate", sync);
		},
	};
}
export type Router = ReturnType<typeof createRouter>;
