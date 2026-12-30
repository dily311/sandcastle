/** Style sheets of the themes, put into the page in the order of `index.css`. Only the default theme comes with the first paint; the others arrive when something wears them. */
import "@fontsource/ibm-plex-sans-kr/400.css";
import "@fontsource/ibm-plex-sans-kr/500.css";
import "@fontsource/ibm-plex-sans-kr/700.css";
import "@fontsource/gowun-batang/400.css";
import "@fontsource/gowun-batang/700.css";
import "@fontsource/ibm-plex-mono/400.css";
import page from "$/styles/base.css?inline";
import tokens from "../tokens/index.css?inline";
import butterDark from "./butter/dark.css?inline";
import butter from "./butter/theme.css?inline";
import darkHues from "./dark-hues.css?inline";
import print from "./print.css?inline";
import soft from "./soft.css?inline";
import style from "./style.css?inline";
import white from "./white/theme.css?inline";
import { THEMES, type ThemeId } from ".";

type Load = () => Promise<unknown>;
interface Sheet {
	file: string;
	/** Always there. White holds the leaves in the margin that every theme may show. */
	css?: string;
	/** Who wears it, when it is not always there. */
	themes?: readonly ThemeId[];
	load?: () => Promise<{ default: string }>;
}

/** The same order as `index.css`: a later sheet wins where two say the same thing. */
export const SHEETS: readonly Sheet[] = [
	{ file: "white/theme.css", css: white },
	{ file: "swiss/theme.css", themes: ["swiss"], load: () => import("./swiss/theme.css?inline") },
	{ file: "watercolor/theme.css", themes: ["watercolor"], load: () => import("./watercolor/theme.css?inline") },
	{ file: "pixel-icons.css", themes: ["pixel-dungeon"], load: () => import("./pixel-icons.css?inline") },
	{ file: "fonts.css", themes: ["pixel-dusk", "pixel-dungeon", "terminal"], load: () => import("./fonts.css?inline") },
	{ file: "dither-cloud/theme.css", themes: ["dither-cloud"], load: () => import("./dither-cloud/theme.css?inline") },
	{ file: "pixel-dusk/theme.css", themes: ["pixel-dusk"], load: () => import("./pixel-dusk/theme.css?inline") },
	{ file: "pixel-dungeon/theme.css", themes: ["pixel-dungeon"], load: () => import("./pixel-dungeon/theme.css?inline") },
	{ file: "terminal/theme.css", themes: ["terminal"], load: () => import("./terminal/theme.css?inline") },
	{ file: "butter/theme.css", css: butter },
	{ file: "dark-hues.css", css: darkHues },
	{ file: "butter/dark.css", css: butterDark },
	{ file: "white/dark.css", themes: ["white"], load: () => import("./white/dark.css?inline") },
	{ file: "print.css", css: print },
	{ file: "soft.css", css: soft },
	{ file: "wave/theme.css", themes: ["wave"], load: () => import("./wave/theme.css?inline") },
	{ file: "wave/dark.css", themes: ["wave"], load: () => import("./wave/dark.css?inline") },
	{ file: "entry/theme.css", themes: ["bloom", "garden"], load: () => import("./entry/theme.css?inline") },
	{ file: "entry/dark.css", themes: ["bloom", "garden"], load: () => import("./entry/dark.css?inline") },
	{ file: "ticket/theme.css", themes: ["ticket"], load: () => import("./ticket/theme.css?inline") },
	{ file: "ticket/dark.css", themes: ["ticket"], load: () => import("./ticket/dark.css?inline") },
	{ file: "kakao/theme.css", themes: ["kakao"], load: () => import("./kakao/theme.css?inline") },
	{ file: "kakao/dark.css", themes: ["kakao"], load: () => import("./kakao/dark.css?inline") },
	{ file: "style.css", css: style },
];

/** Faces a theme names that do not come with the first paint, by family. */
const FACES: Record<string, readonly Load[]> = {
	Inter: [() => import("@fontsource/inter/400.css"), () => import("@fontsource/inter/500.css"), () => import("@fontsource/inter/700.css"), () => import("@fontsource/inter/900.css")],
	"Gowun Dodum": [() => import("@fontsource/gowun-dodum/400.css")],
	"Nanum Myeongjo": [() => import("@fontsource/nanum-myeongjo/700.css"), () => import("@fontsource/nanum-myeongjo/800.css")],
	Orbit: [() => import("@fontsource/orbit/400.css")],
	"Nanum Gothic Coding": [() => import("@fontsource/nanum-gothic-coding/400.css"), () => import("@fontsource/nanum-gothic-coding/700.css")],
	"PT Sans": [() => import("@fontsource/pt-sans/400.css"), () => import("@fontsource/pt-sans/700.css")],
	"Nanum Brush Script": [() => import("@fontsource/nanum-brush-script/400.css")],
	"Mrs Saint Delafield": [() => import("@fontsource/mrs-saint-delafield/400.css")],
	"Bodoni Moda": [() => import("@fontsource/bodoni-moda/400.css")],
	Diphylleia: [() => import("@fontsource/diphylleia/400.css")],
	Hahmlet: [() => import("@fontsource/hahmlet/900.css")],
	"Special Elite": [() => import("@fontsource/special-elite/400.css")],
};
/** The families each theme names in its sheets. */
export const THEME_FONTS: Partial<Record<ThemeId, readonly string[]>> = {
	swiss: ["Inter"],
	watercolor: ["Gowun Dodum", "Nanum Myeongjo"],
	"dither-cloud": ["Orbit"],
	"pixel-dusk": ["Gowun Dodum"],
	terminal: ["Nanum Gothic Coding"],
	wave: ["PT Sans", "Gowun Dodum", "Nanum Brush Script", "Mrs Saint Delafield"],
	bloom: ["Bodoni Moda", "Diphylleia"],
	garden: ["Bodoni Moda", "Diphylleia"],
	ticket: ["Hahmlet", "Special Elite"],
};

const slots = new Map<string, HTMLStyleElement>();
const pending = new Map<string, Promise<void>>();
const filled = new Set<string>();

/** Puts the shared values, every theme sheet and the base of the page in their places before the styles of the parts, so the parts still win as before. The sheets not loaded yet stay empty. */
export function installThemeStyles() {
	if (slots.size) return;
	const head = document.head;
	const before = head.querySelector('link[rel="stylesheet"], style[data-vite-dev-id]');
	for (const { file, css } of [{ file: "tokens", css: tokens }, ...SHEETS, { file: "page", css: page }]) {
		const slot = document.createElement("style");
		slot.dataset.sheet = file;
		if (css !== undefined) slot.textContent = css;
		head.insertBefore(slot, before);
		slots.set(file, slot);
	}
}

const once = (key: string, run: () => Promise<void>) => {
	let done = pending.get(key);
	if (!done) {
		done = run().catch(error => {
			pending.delete(key);
			throw error;
		});
		pending.set(key, done);
	}
	return done;
};

const builtIn = (id: string): id is ThemeId => THEMES.some(theme => theme.id === id);
/** `data-theme` says `<id>-dark` for the dark one. */
const baseOf = (dressed: string) => (builtIn(dressed) ? dressed : dressed.replace(/-dark$/, ""));

/** Loads what a built-in theme needs, light and dark. Nothing to do for the default one or a theme a person made. */
export function ensureThemeLoaded(theme: string): Promise<void> {
	const id = baseOf(theme);
	if (!builtIn(id)) return Promise.resolve();
	installThemeStyles();
	const sheets = SHEETS.filter(sheet => sheet.load && sheet.themes?.includes(id)).map(({ file, load }) =>
		once(file, async () => {
			const { default: css } = await load!();
			slots.get(file)!.textContent = css;
			filled.add(file);
		}),
	);
	return Promise.all([...sheets, ...(THEME_FONTS[id] ?? []).map(ensureFontLoaded)]).then(() => {});
}

/** Whether a theme can be worn without waiting. */
export const isThemeLoaded = (theme: string): boolean => {
	const id = baseOf(theme);
	return !builtIn(id) || SHEETS.every(({ file, load, themes }) => !load || !themes?.includes(id) || filled.has(file));
};

/** One of the faces that come with the app. Families it does not bring, like those a person imported, need nothing. */
export function ensureFontLoaded(family: string): Promise<void> {
	const loads = FACES[family];
	if (!loads) return Promise.resolve();
	return once(`font:${family}`, () => Promise.all(loads.map(load => load())).then(() => {}));
}

/** For the gallery, where every theme shows at once. */
export const ensureAllThemesLoaded = (): Promise<void> => Promise.all(THEMES.map(theme => ensureThemeLoaded(theme.id))).then(() => {});
