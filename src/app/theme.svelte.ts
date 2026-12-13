import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
	CssSnippet_Serialize as CssSnippet,
	ThemeChatSetting_Serialize as ThemeChatSetting,
	ThemeSetting_Serialize as ThemeSetting,
} from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { fileSrc } from "$shared/ipc/file";
import { ACCENTS, DEFAULT_ACCENT, accentValue, isHexColor } from "$shared/ui/accents";
import { gradientCss, gradientOf } from "$shared/ui/backgrounds";
import { DEFAULT_GRAY, grayScale } from "$shared/ui/grays";
import { BUILTIN_THEMES, builtinId, colorsToCss, withLegacy, type ThemeColors } from "$shared/ui/themes";
import { applyUserFont } from "$shared/ui/userFont";

export type { CssSnippet, ThemeChatSetting };

const DEFAULT_CHAT: ThemeChatSetting = {
	showTimestamps: true,
	showAvatars: true,
	showMultiCharAvatars: false,
	messageStyle: "document",
	showModelName: false,
	showTokens: false,
	charAvatarFrame: "circle",
	charAvatarFrameImage: null,
	userAvatarFrame: "circle",
	userAvatarFrameImage: null,
};

const FALLBACK: ThemeSetting = {
	mode: "system",
	selectTheme: "default",
	isFrameless: true,
	accentColor: DEFAULT_ACCENT,
	fontSize: 16,
	grayTone: DEFAULT_GRAY,
	snippets: [],
	backgroundImage: null,
	backgrounds: [],
	backgroundOpacity: 0.35,
	fonts: [],
	appFont: null,
	textFont: null,
	monoFont: null,
	chat: DEFAULT_CHAT,
};

interface Active {
	colors: ThemeColors;
	css: string;
	accent?: string | null;
	gray?: string | null;
	chat?: ThemeChatSetting | null;
}
const NONE: Active = { colors: { light: {}, dark: {} }, css: "" };

const SCRIM_COLOR_KEY = "sc.bg.scrimColor";
function loadScrimColor(): string | null {
	try {
		const v = localStorage.getItem(SCRIM_COLOR_KEY);
		return v && /^#[0-9a-f]{6}$/i.test(v) ? v : null;
	} catch {
		return null;
	}
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
	return typeof v === "object" && v !== null && !Array.isArray(v);
}

function normalizeSetting(raw: unknown): ThemeSetting {
	if (!isPlainObject(raw)) return { ...FALLBACK, chat: { ...DEFAULT_CHAT } };
	const r = raw as Partial<ThemeSetting>;
	return {
		...FALLBACK,
		...r,
		snippets: Array.isArray(r.snippets) ? r.snippets : [],
		backgrounds: Array.isArray(r.backgrounds) ? r.backgrounds : [],
		fonts: Array.isArray(r.fonts) ? r.fonts : [],
		chat: isPlainObject(r.chat) ? { ...DEFAULT_CHAT, ...(r.chat as Partial<ThemeChatSetting>) } : { ...DEFAULT_CHAT },
	};
}

class Theme {
	setting = $state<ThemeSetting>({ ...FALLBACK, chat: { ...DEFAULT_CHAT } });
	systemDark = $state(false);
	scrimColor = $state<string | null>(loadScrimColor());
	private active = $state<Active>(NONE);
	private previewing: Active | null = null;
	private initialized = false;

	get dark() {
		return this.setting.mode === "dark" || (this.setting.mode === "system" && this.systemDark);
	}
	get accentId() {
		const a = this.setting.accentColor;
		return ACCENTS.some((x) => x.id === a) || isHexColor(a) ? a : DEFAULT_ACCENT;
	}
	private get effAccent() {
		const a = this.active.accent;
		return a && (ACCENTS.some((x) => x.id === a) || isHexColor(a)) ? a : this.accentId;
	}
	private get effGray() {
		return this.active.gray || this.setting.grayTone || DEFAULT_GRAY;
	}
	get snippets(): CssSnippet[] {
		return this.setting.snippets ?? [];
	}
	get chat(): ThemeChatSetting {
		const c = this.active.chat ?? this.setting.chat;
		return {
			showTimestamps: c?.showTimestamps ?? DEFAULT_CHAT.showTimestamps,
			showAvatars: c?.showAvatars ?? DEFAULT_CHAT.showAvatars,
			showMultiCharAvatars: c?.showMultiCharAvatars ?? DEFAULT_CHAT.showMultiCharAvatars,
			messageStyle: this.setting.chat?.messageStyle ?? c?.messageStyle ?? DEFAULT_CHAT.messageStyle,
			showModelName: this.setting.chat?.showModelName ?? c?.showModelName ?? DEFAULT_CHAT.showModelName,
			showTokens: this.setting.chat?.showTokens ?? c?.showTokens ?? DEFAULT_CHAT.showTokens,
			charAvatarFrame: c?.charAvatarFrame ?? DEFAULT_CHAT.charAvatarFrame,
			charAvatarFrameImage: c?.charAvatarFrameImage ?? DEFAULT_CHAT.charAvatarFrameImage,
			userAvatarFrame: c?.userAvatarFrame ?? DEFAULT_CHAT.userAvatarFrame,
			userAvatarFrameImage: c?.userAvatarFrameImage ?? DEFAULT_CHAT.userAvatarFrameImage,
		};
	}

	async updateChat(patch: Partial<ThemeChatSetting>) {
		const cur = this.setting.chat ?? DEFAULT_CHAT;
		await this.update({ chat: { ...DEFAULT_CHAT, ...cur, ...patch } });
	}

	async init() {
		if (!this.initialized && typeof window !== "undefined" && typeof window.matchMedia === "function") {
			this.initialized = true;
			const mq = window.matchMedia("(prefers-color-scheme: dark)");
			this.systemDark = mq.matches;
			mq.addEventListener?.("change", (e) => {
				this.systemDark = e.matches;
				this.apply();
			});
		}
		const loaded = await call(commands.getThemeSetting(), { source: "theme", silent: true }).catch(() => null);
		this.setting = normalizeSetting(loaded);
		await this.loadActive();
		this.apply();
		this.applyFrame();
	}

	async update(patch: Partial<ThemeSetting>) {
		this.setting = normalizeSetting({ ...this.setting, ...patch });
		if ("selectTheme" in patch) await this.loadActive();
		this.apply();
		if ("isFrameless" in patch) this.applyFrame();
		await call(commands.updateThemeSetting(patch), { source: "theme" });
	}

	async reload() {
		await this.loadActive();
		this.apply();
	}

	private async loadActive() {
		const key = this.setting.selectTheme || "default";
		const bid = builtinId(key);
		if (key === "default") this.active = NONE;
		else if (bid) this.active = { colors: BUILTIN_THEMES.find((t) => t.id === bid)?.colors ?? NONE.colors, css: "" };
		else {
			const t = await call(commands.loadTheme(key), { source: "theme", silent: true }).catch(() => null);
			this.active =
				t && isPlainObject(t)
					? {
							colors: withLegacy(
								{ light: t.colors?.light ?? {}, dark: t.colors?.dark ?? {} },
								t.cssContent ?? "",
							),
							css: t.cssContent ?? "",
							accent: t.accentColor ?? null,
							gray: t.grayTone ?? null,
							chat: t.chat ?? null,
						}
					: NONE;
		}
	}

	preview(draft: Active | null) {
		this.previewing = draft;
		this.apply();
	}

	apply() {
		if (typeof document === "undefined") return;
		const root = document.documentElement;
		const mode = this.dark ? "dark" : "light";
		const cur = this.previewing ?? this.active;
		root.dataset.theme = mode;
		root.style.setProperty("--accent", cur.colors[mode]["--accent"]?.trim() || accentValue(this.effAccent, this.dark));
		grayScale(this.effGray, this.dark).forEach((c, i) => root.style.setProperty(`--gray-${i + 1}`, c));
		root.style.fontSize = `${this.setting.fontSize ?? 16}px`;
		applyUserFont(root, this.setting);
		this.style("user-theme").textContent = [colorsToCss(cur.colors), cur.css].filter((s) => s.trim()).join("\n\n");
		this.applyBackground();
		this.style("user-snippets").textContent = this.snippets
			.filter((s) => s.enabled && s.css.trim())
			.map((s) => `/* ${s.name.replace(/\*\//g, "")} */\n${s.css}`)
			.join("\n\n");
	}

	private applyBackground() {
		const root = document.documentElement;
		const el = this.style("user-background");
		const value = this.setting.backgroundImage;
		const gradient = gradientOf(value);
		const url = gradient ? null : value ? fileSrc(value) : null;
		if (!url && !gradient) {
			delete root.dataset.bgImage;
			el.textContent = "";
			return;
		}
		el.textContent = "";
		const cs = getComputedStyle(root);
		const read = (name: string) => cs.getPropertyValue(name).trim() || "transparent";
		const baseBg = read("--bg");
		const baseSurface = read("--surface");
		const baseSurface2 = read("--surface-2");
		const baseSunken = read("--bg-sunken");

		const scrim = Math.min(1, Math.max(0, this.setting.backgroundOpacity ?? 0.35));
		const scrimColor = this.scrimColor || baseBg;
		const bgValue = gradient ? gradientCss(gradient) : `url("${(url ?? "").replace(/"/g, "%22")}")`;
		const panelBg = this.dark
			? `color-mix(in srgb, ${baseBg} 74%, transparent)`
			: `color-mix(in srgb, ${baseBg} 80%, transparent)`;
		const panelSurface = `color-mix(in srgb, ${baseSurface} 80%, transparent)`;
		const panelSurface2 = this.dark
			? `color-mix(in srgb, ${baseSurface2} 72%, transparent)`
			: `color-mix(in srgb, ${baseSurface2} 80%, transparent)`;
		const panelSunken = this.dark
			? `color-mix(in srgb, ${baseSunken} 68%, transparent)`
			: `color-mix(in srgb, ${baseSunken} 80%, transparent)`;
		const scrimPercent = `${Math.round(scrim * 100)}%`;
		root.dataset.bgImage = "";
		el.textContent = [
			`:root[data-bg-image] {`,
			`  --bg-solid: ${baseBg};`,
			`  --surface-solid: ${baseSurface};`,
			`  --bg: ${panelBg};`,
			`  --surface: ${panelSurface};`,
			`  --surface-2: ${panelSurface2};`,
			`  --bg-sunken: ${panelSunken};`,
			`  --chat-bg-image: ${bgValue};`,
			`  --chat-bg-scrim-color: ${scrimColor};`,
			`  --chat-bg-scrim-alpha: ${scrim};`,
			`}`,
			`:root[data-bg-image] body {`,
			`  background-color: ${baseBg};`,
			`  background-image: ${bgValue};`,
			`  background-position: center;`,
			`  background-size: cover;`,
			`  background-repeat: no-repeat;`,
			`  background-attachment: scroll;`,
			`}`,
			`:root[data-bg-image][data-bg-scrim] body {`,
			`  background-image: linear-gradient(color-mix(in srgb, ${scrimColor} ${scrimPercent}, transparent), color-mix(in srgb, ${scrimColor} ${scrimPercent}, transparent)), ${bgValue};`,
			`}`,
			`:root[data-bg-image] .sidebar,`,
			`:root[data-bg-image] .convs,`,
			`:root[data-bg-image] .sc-side-panel {`,
			`  --bg: ${panelBg};`,
			`  --surface: ${panelSurface};`,
			`  --surface-2: ${panelSurface2};`,
			`  --bg-sunken: ${panelSunken};`,
			`}`,
		].join("\n");
	}

	setScrimColor(color: string | null) {
		this.scrimColor = color && /^#[0-9a-f]{6}$/i.test(color) ? color : null;
		try {
			if (this.scrimColor) localStorage.setItem(SCRIM_COLOR_KEY, this.scrimColor);
			else localStorage.removeItem(SCRIM_COLOR_KEY);
		} catch {
			// ignore storage failure
		}
		this.applyBackground();
	}

	async setBackground(value: string | null) {
		const patch: Partial<ThemeSetting> = { backgroundImage: value };
		if (value && !this.setting.backgroundImage && Math.abs((this.setting.backgroundOpacity ?? 0.82) - 0.82) < 0.001) {
			patch.backgroundOpacity = 0.35;
		}
		await this.update(patch);
	}

	async addBackgrounds(paths: string[], select = false) {
		if (!paths.length) return;
		const added = await call(commands.importGalleryImages(paths), { source: "theme" });
		if (!added.length) return;
		const newPaths = added.map((a) => a.path);
		const backgrounds = [...new Set([...(this.setting.backgrounds ?? []), ...newPaths])];
		await this.update({
			backgrounds,
			...(select ? { backgroundImage: newPaths[newPaths.length - 1] } : {}),
		});
	}

	async removeBackground(path: string) {
		const backgrounds = (this.setting.backgrounds ?? []).filter((p) => p !== path);
		await this.update({
			backgrounds,
			...(this.setting.backgroundImage === path ? { backgroundImage: null } : {}),
		});
	}

	private applyFrame() {
		if (!isTauri() || (typeof navigator !== "undefined" && /Android|iPhone|iPad|iPod/i.test(navigator.userAgent))) {
			return;
		}
		const win = getCurrentWindow();
		if (typeof win?.setDecorations === "function") {
			void win.setDecorations(!this.setting.isFrameless).catch(() => {});
		}
	}

	private style(id: string) {
		let el = document.getElementById(id) as HTMLStyleElement | null;
		if (!el) {
			el = document.createElement("style");
			el.id = id;
			document.head.appendChild(el);
			if (id === "user-theme") document.getElementById("user-snippets")?.before(el);
			if (id === "user-background") document.getElementById("user-snippets")?.before(el);
		}
		return el;
	}

	async saveSnippets(list: CssSnippet[]) {
		await this.update({ snippets: list });
	}
}

export const theme = new Theme();
