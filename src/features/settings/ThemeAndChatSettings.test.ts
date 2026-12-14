import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import "$/lib/utils/i18n";
import { theme } from "$/app/theme.svelte";
import type { AppSetting_Serialize, ThemeSetting_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { appSetting } from "$shared/stores/appSetting.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import ChatSection from "./ChatSection.svelte";
import GeneralSection from "./GeneralSection.svelte";
import SettingsPage from "./SettingsPage.svelte";
import { createFakeSettingsStore } from "./settingsStore";
import ThemeEditor from "./ThemeEditor.svelte";
import ThemeSection from "./ThemeSection.svelte";

function defaultThemeSetting(): ThemeSetting_Serialize {
	return {
		mode: "dark",
		selectTheme: "default",
		isFrameless: false,
		accentColor: "seaglass",
		fontSize: 16,
		grayTone: "slate",
		snippets: [],
		backgroundImage: null,
		backgrounds: [],
		backgroundOpacity: 0.35,
		fonts: [],
		appFont: null,
		textFont: null,
		monoFont: null,
		chat: {
			showTimestamps: true,
			showAvatars: true,
			showMultiCharAvatars: false,
			messageStyle: "normal",
			showModelName: false,
			showTokens: false,
			charAvatarFrame: "none",
			charAvatarFrameImage: null,
			userAvatarFrame: "none",
			userAvatarFrameImage: null,
		},
	};
}

function defaultAppSetting(): AppSetting_Serialize {
	return {
		language: "ko",
		selectedPreset: "",
		sendOnEnter: true,
		allowExternalMedia: false,
		selectedApiProfile: null,
		selectedModel: null,
		reasoningEffort: null,
		selectedCharacterId: null,
		selectedPersonaId: "",
		checkUpdatesOnStart: false,
		aiCallLog: false,
		typing: { style: "blink", text: "", image: null },
		time: { defaultDriver: "realtime", clockCapHours: 24, narrativeStepSeconds: 60 },
	};
}

describe("Theme, Chat, and General Settings", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		appSetting.reset();
		toasts.items = [];
		document.documentElement.removeAttribute("data-theme");
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("loads theme engine and applies data-theme and --accent to documentElement", async () => {
		const setting = defaultThemeSetting();
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_theme_setting":
					return setting;
				case "get_theme_list":
					return [];
				default:
					return null;
			}
		});

		await theme.init();
		expect(document.documentElement.dataset.theme).toBe("dark");
		expect(document.documentElement.style.getPropertyValue("--accent")).toBe("#0bd8b6");
	});

	it("renders ThemeSection and saves theme mode changes", async () => {
		let setting = defaultThemeSetting();
		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "get_theme_setting":
					return setting;
				case "update_theme_setting": {
					const patch = (args?.patch ?? {}) as Partial<ThemeSetting_Serialize>;
					setting = { ...setting, ...patch };
					return setting;
				}
				case "get_theme_list":
					return [];
				default:
					return [];
			}
		});

		await theme.init();
		render(ThemeSection);

		await waitFor(() => expect(screen.getByRole("heading", { name: "테마" })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("radio", { name: "밝게" }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "update_theme_setting")).toBe(true));
		expect(document.documentElement.dataset.theme).toBe("light");
	});

	it("renders ThemeEditor for a new theme and saves via save_theme", async () => {
		mock = installInvokeMock((cmd) => {
			switch (cmd) {
				case "get_theme_setting":
					return defaultThemeSetting();
				case "save_theme":
					return null;
				case "update_theme_setting":
					return defaultThemeSetting();
				case "load_theme":
					return null;
				default:
					return [];
			}
		});

		render(ThemeEditor, { props: { editKey: "new" } });
		await waitFor(() => expect(screen.getByRole("button", { name: "저장" })).toBeInTheDocument());

		const nameInput = screen.getAllByRole("textbox")[0];
		await fireEvent.input(nameInput, { target: { value: "바다 테마" } });
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "save_theme")).toBe(true));
	});

	it("renders ChatSection and GeneralSection and persists app settings", async () => {
		let setting = defaultAppSetting();
		mock = installInvokeMock((cmd, args) => {
			switch (cmd) {
				case "get_app_setting":
					return setting;
				case "update_app_setting": {
					const patch = (args?.patch ?? {}) as Partial<AppSetting_Serialize>;
					setting = { ...setting, ...patch };
					return setting;
				}
				case "get_theme_setting":
					return defaultThemeSetting();
				case "update_theme_setting":
					return defaultThemeSetting();
				default:
					return [];
			}
		});

		render(GeneralSection);
		await waitFor(() => expect(screen.getByRole("heading", { name: "기본 설정" })).toBeInTheDocument());

		render(ChatSection);
		await waitFor(() => expect(screen.getByRole("heading", { name: "대화" })).toBeInTheDocument());

		const enterSwitch = screen.getByRole("switch", { name: "Enter로 보내기" });
		await fireEvent.click(enterSwitch);
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "update_app_setting")).toBe(true));
	});

	it("exposes general, theme, and chat tabs in SettingsPage", async () => {
		mock = installInvokeMock((cmd) => {
			if (cmd === "get_theme_setting") return defaultThemeSetting();
			if (cmd === "get_app_setting") return defaultAppSetting();
			return [];
		});

		const store = createFakeSettingsStore();
		render(SettingsPage, { props: { store } });

		expect(screen.getByRole("button", { name: "기본 설정" })).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "테마" })).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "대화" })).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: "기본 설정" }));
		await waitFor(() => expect(screen.getByRole("heading", { name: "기본 설정" })).toBeInTheDocument());
	});
});
