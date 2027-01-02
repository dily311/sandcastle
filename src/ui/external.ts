/** Media from other sites. An address stays plain text until someone lets it be asked for. */
export interface Address {
	url: string;
	site: string;
}
/** Only HTTPS, and never one with a name and password inside. */
export function addressOf(raw: string): Address | null {
	if (!/^\s*https:\/\//i.test(raw)) return null;
	try {
		const { href, hostname, username, password } = new URL(raw.trim());
		return username || password ? null : { url: href, site: hostname };
	} catch {
		return null;
	}
}

export type MediaTag = "img" | "audio" | "video";
export function tagOf(url: string): MediaTag {
	const path = new URL(url).pathname;
	return /\.(mp4|webm|mov|m4v)$/i.test(path) ? "video" : /\.(mp3|ogg|oga|wav|m4a|flac|opus)$/i.test(path) ? "audio" : "img";
}
const escape = (text: string) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");
export const mediaHtml = (tag: MediaTag, url: string, alt: string) => `<${tag} src="${escape(url)}" ${tag === "img" ? "alt" : "title"}="${escape(alt)}">${tag === "img" ? "" : `</${tag}>`}`;

/** What is inside the app already. */
const inside = (raw: string) => /^\s*(data:|blob:|#)/i.test(raw);
const ADDRESSES = ["src", "poster", "href", "xlink:href", "background", "action", "formaction"];
/** These would ask for something as soon as the page is there, or take it somewhere else. */
const NEVER = "script, meta, base, link, iframe, frame, object, embed, portal";
const CSS_URL = /url\(\s*(?:"([^"]*)"|'([^']*)'|([^)]*))\s*\)/gi;
const CSS_IMPORT = /@import\s+(?:url\(\s*(?:"([^"]*)"|'([^']*)'|([^)]*))\s*\)|"([^"]*)"|'([^']*)')[^;]*;?/gi;

const srcsetUrls = (set: string) =>
	set
		.trim()
		.split(/,\s+|\s*,\s*(?=[a-z][a-z0-9+.-]*:|\/\/)/i)
		.map(part => part.trim().split(/\s/)[0])
		.filter(Boolean);

const hasInternalMedia = (media: Element) => {
	const tag = media.tagName.toLowerCase();
	if (tag === "picture") return inside(media.querySelector("img")?.getAttribute("src") ?? "");
	if (tag === "img") return inside(media.getAttribute("src") ?? "");
	return inside(media.getAttribute("src") ?? "") || [...media.querySelectorAll("source")].some(source => inside(source.getAttribute("src") ?? ""));
};

/**
 * The page with its outside media, or with a button for each while they are not `shown`.
 * Without a button renderer or with `allowButtons` false, when `shown` is false, external media and URLs are stripped silently.
 * It is read without being drawn, so that reading it asks for nothing.
 */
export function pageWith(
	html: string,
	shown: boolean,
	button?: (site: string, alt: string) => string,
	allowButtons = true,
): { html: string; sites: string[] } {
	const page = new DOMParser().parseFromString(html, "text/html");
	const sites = new Set<string>();
	let buttons = 0;
	/** Whether the address may stay. */
	const pass = (raw: string) => {
		if (inside(raw)) return true;
		const address = addressOf(raw);
		if (address) sites.add(address.site);
		return address !== null && shown;
	};
	const css = (text: string) =>
		text
			.replace(CSS_IMPORT, (whole, a?: string, b?: string, c?: string, d?: string, e?: string) => (pass(a ?? b ?? c ?? d ?? e ?? "") ? whole : ""))
			.replace(CSS_URL, (whole, a?: string, b?: string, c?: string) => (pass(a ?? b ?? c ?? "") ? whole : "none"));

	page.querySelectorAll(NEVER).forEach(one => one.remove());
	for (const media of page.querySelectorAll("img, audio, video, picture")) {
		const parts = [media, ...media.querySelectorAll("img, source")];
		const rawUrls = parts.flatMap(part => [
			part.getAttribute("src") ?? "",
			part.getAttribute("poster") ?? "",
			...srcsetUrls(part.getAttribute("srcset") ?? ""),
		]);
		const site = rawUrls.flatMap(raw => addressOf(raw) ?? [])[0]?.site;
		if (shown || !site || !page.contains(media)) continue;
		if (!button || !allowButtons) {
			if (!hasInternalMedia(media)) media.remove();
			sites.add(site);
			continue;
		}
		const stand = page.createElement("button");
		stand.type = "button";
		stand.dataset.external = "";
		stand.textContent = button(site, media.getAttribute("alt") ?? "");
		media.replaceWith(stand);
		sites.add(site);
		buttons++;
	}
	for (const one of page.querySelectorAll("*")) {
		if (one.tagName !== "A" || !allowButtons || (!shown && !button)) {
			for (const name of ADDRESSES) {
				if (one.hasAttribute(name) && !pass(one.getAttribute(name)!)) one.removeAttribute(name);
			}
		}
		const set = one.getAttribute("srcset");
		if (set !== null && !srcsetUrls(set).every(pass)) one.removeAttribute("srcset");
		const style = one.getAttribute("style");
		if (style !== null) {
			const next = css(style);
			if (next !== style) one.setAttribute("style", next);
		}
		if (one.tagName.toLowerCase() === "style") one.textContent = css(one.textContent ?? "");
	}
	for (const media of page.querySelectorAll("audio, video")) {
		media.removeAttribute("autoplay");
		media.setAttribute("controls", "");
	}
	if (!shown && button && allowButtons && sites.size && !buttons) {
		const stand = page.createElement("button");
		stand.type = "button";
		stand.dataset.external = "";
		stand.textContent = button([...sites][0], "");
		page.body.append(stand);
	}
	return { html: page.head.innerHTML + page.body.outerHTML, sites: [...sites] };
}
