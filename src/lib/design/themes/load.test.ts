import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { THEMES } from ".";
import { SHEETS, THEME_FONTS, ensureAllThemesLoaded, ensureThemeLoaded, installThemeStyles, isThemeLoaded } from "./load";

const indexOrder = [...readFileSync("src/lib/design/themes/index.css", "utf8").matchAll(/@import '\.\/([^']+)'/g)].map(([, file]) => file);

describe("theme sheets", () => {
	it("keep the order of index.css, which the contrast check reads", () => {
		expect(SHEETS.map(sheet => sheet.file)).toEqual(indexOrder);
	});

	it("bring the default theme and the shared sheets with the first paint", () => {
		const eager = SHEETS.filter(sheet => sheet.css !== undefined).map(sheet => sheet.file);
		expect(eager).toEqual(["white/theme.css", "butter/theme.css", "dark-hues.css", "butter/dark.css", "print.css", "soft.css", "style.css"]);
		for (const sheet of SHEETS) expect(sheet.css !== undefined || (sheet.load !== undefined && !!sheet.themes?.length)).toBe(true);
	});

	it("name a sheet for every theme that has its own folder", () => {
		for (const { id } of THEMES) {
			if (id === "butter" || id === "kakao" || id === "white") continue;
			const own = id === "bloom" || id === "garden" ? "entry" : id;
			expect(SHEETS.some(sheet => sheet.file.startsWith(`${own}/`) && sheet.themes?.includes(id))).toBe(true);
		}
		for (const id of Object.keys(THEME_FONTS)) expect(THEMES.some(theme => theme.id === id)).toBe(true);
	});

	it("put every sheet in order before the styles of the app, and fill one when its theme is asked for", async () => {
		const app = document.createElement("link");
		app.rel = "stylesheet";
		document.head.append(app);
		installThemeStyles();
		const slots = [...document.head.querySelectorAll<HTMLStyleElement>("style[data-sheet]")];
		expect(slots.map(slot => slot.dataset.sheet)).toEqual(["tokens", ...indexOrder, "page"]);
		expect(slots.every(slot => slot.compareDocumentPosition(app) & Node.DOCUMENT_POSITION_FOLLOWING)).toBe(true);

		expect(isThemeLoaded("butter-dark")).toBe(true);
		expect(isThemeLoaded("t-own")).toBe(true);
		expect(isThemeLoaded("ticket-dark")).toBe(false);
		await ensureThemeLoaded("ticket-dark");
		expect(isThemeLoaded("ticket")).toBe(true);
		await ensureAllThemesLoaded();
		expect(THEMES.every(theme => isThemeLoaded(theme.id))).toBe(true);
		app.remove();
	});
});
