/** The themes that come with the app. What each looks like is in `themes/<id>/`, and its name in the texts under `theme.<id>`. */
export type Mode = "light" | "dark";
export const THEMES = [
	{ id: "butter", modes: ["light", "dark"] },
	{ id: "white", modes: ["light", "dark"] },
	{ id: "swiss", modes: ["light"] },
	{ id: "watercolor", modes: ["light"] },
	{ id: "wave", modes: ["light", "dark"] },
	{ id: "bloom", modes: ["light", "dark"] },
	{ id: "garden", modes: ["light", "dark"] },
	{ id: "ticket", modes: ["light", "dark"] },
	{ id: "dither-cloud", modes: ["light"] },
	{ id: "pixel-dusk", modes: ["light"] },
	{ id: "pixel-dungeon", modes: ["light"] },
	{ id: "terminal", modes: ["light"] },
	{ id: "kakao", modes: ["light", "dark"] },
] as const satisfies readonly { id: string; modes: readonly Mode[] }[];
export type ThemeId = (typeof THEMES)[number]["id"];
/** Themes whose large picture can be left out. */
export const PICTURED: ReadonlySet<string> = new Set<ThemeId>(["wave", "bloom", "garden", "terminal"]);
export const DEFAULT_THEME: ThemeId = "butter";
