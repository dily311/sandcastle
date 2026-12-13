const KEY = "sc.sidebar";
const WIDTH_KEY = "sc.sidebar.width";
export const SIDEBAR_MIN = 180;
export const SIDEBAR_MAX = 480;
const SIDEBAR_DEFAULT = 220;
export const MOBILE_QUERY = "(max-width: 900px)";
const PHONE_LANDSCAPE_QUERY = "(max-height: 600px)";
const IS_MOBILE_UA = typeof navigator !== "undefined" && /Android|iPhone|iPad|iPod/i.test(navigator.userAgent);

function load() {
	try {
		return localStorage.getItem(KEY) !== "0";
	} catch {
		return true;
	}
}
function loadWidth() {
	try {
		const n = Number(localStorage.getItem(WIDTH_KEY));
		return Number.isFinite(n) && n >= SIDEBAR_MIN && n <= SIDEBAR_MAX ? n : SIDEBAR_DEFAULT;
	} catch {
		return SIDEBAR_DEFAULT;
	}
}
function media(q: string) {
	return typeof window !== "undefined" && typeof window.matchMedia === "function" ? window.matchMedia(q) : null;
}

class Layout {
	private pinned = $state(load());
	sidebarWidth = $state(loadWidth());
	drawer = $state(false);
	chromeHidden = $state(false);
	mobile = $state(IS_MOBILE_UA);
	private narrowWidth = $state(media(MOBILE_QUERY)?.matches ?? false);
	private shortHeight = $state(media(PHONE_LANDSCAPE_QUERY)?.matches ?? false);
	readonly desktop = !IS_MOBILE_UA;
	touch = $state(media("(hover: none)")?.matches ?? false);

	constructor() {
		media(MOBILE_QUERY)?.addEventListener("change", (e) => {
			this.narrowWidth = e.matches;
			this.drawer = false;
		});
		media(PHONE_LANDSCAPE_QUERY)?.addEventListener("change", (e) => {
			this.shortHeight = e.matches;
			this.drawer = false;
		});
		media("(hover: none)")?.addEventListener("change", (e) => (this.touch = e.matches));
	}

	get narrow() {
		return this.narrowWidth || (this.mobile && this.shortHeight);
	}

	get sidebar() {
		return this.narrow ? this.drawer : this.pinned;
	}
	toggleSidebar() {
		if (this.narrow) {
			this.drawer = !this.drawer;
			return;
		}
		this.pinned = !this.pinned;
		try {
			localStorage.setItem(KEY, this.pinned ? "1" : "0");
		} catch {
			// ignore storage failure
		}
	}
	setSidebarWidth(w: number, save = false) {
		this.sidebarWidth = Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, w)));
		if (!save) return;
		try {
			localStorage.setItem(WIDTH_KEY, String(this.sidebarWidth));
		} catch {
			// ignore storage failure
		}
	}
	closeDrawer() {
		this.drawer = false;
	}
}

export const layout = new Layout();
