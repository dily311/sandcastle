import { fileSrc } from "$shared/ipc/file";

export interface UserFont {
	name: string;
	path: string;
}

const STYLE_ID = "sc-user-font";

export function fontFamilyOf(path: string): string {
	const file = path.split(/[\\/]/).pop() ?? "font";
	return `SC-${file.replace(/\.[^.]+$/, "").replace(/[^a-zA-Z0-9-]/g, "")}`;
}

function formatOf(path: string): string {
	const ext = path.split(".").pop()?.toLowerCase();
	return ext === "woff2" ? "woff2" : ext === "woff" ? "woff" : ext === "otf" ? "opentype" : "truetype";
}

const faceCss = (path: string) => {
	const src = fileSrc(path);
	return src ? `@font-face{font-family:"${fontFamilyOf(path)}";src:url("${src.replace(/"/g, "%22")}") format("${formatOf(path)}");font-display:swap}` : "";
};

function styleEl(id: string): HTMLStyleElement {
	let el = document.getElementById(id) as HTMLStyleElement | null;
	if (!el) {
		el = document.createElement("style");
		el.id = id;
		document.head.appendChild(el);
	}
	return el;
}

function parseFonts(raw: unknown): UserFont[] {
	if (!Array.isArray(raw)) return [];
	return raw.filter(
		(x): x is UserFont =>
			typeof x === "object" && x !== null && typeof (x as UserFont).path === "string" && typeof (x as UserFont).name === "string",
	);
}

export function applyUserFont(
	root: HTMLElement,
	s: { fonts?: unknown[]; appFont?: string | null; textFont?: string | null; monoFont?: string | null },
) {
	const available = new Set(parseFonts(s.fonts).map((f) => f.path));
	const pick = (p: string | null | undefined) => (p && available.has(p) ? p : null);
	const ui = pick(s.appFont);
	const text = pick(s.textFont);
	const mono = pick(s.monoFont);

	const used = [...new Set([ui, text, mono].filter((x): x is string => !!x))];
	if (!used.length) {
		document.getElementById(STYLE_ID)?.remove();
	} else {
		styleEl(STYLE_ID).textContent = used.map((p) => faceCss(p)).join("\n");
	}

	if (ui) root.style.setProperty("--font-user", `"${fontFamilyOf(ui)}"`);
	else root.style.removeProperty("--font-user");

	if (text) root.style.setProperty("--font-user-text", `"${fontFamilyOf(text)}"`);
	else root.style.removeProperty("--font-user-text");

	if (mono) root.style.setProperty("--font-user-mono", `"${fontFamilyOf(mono)}"`);
	else root.style.removeProperty("--font-user-mono");
}
