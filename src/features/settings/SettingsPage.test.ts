import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { BudgetLimits_Serialize, PluginSetting, ProviderProfile_Serialize } from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import SettingsPage from "./SettingsPage.svelte";
import { createFakeSettingsStore, createIpcSettingsStore } from "./settingsStore";

function setupBackendMock(seed?: {
	profiles?: ProviderProfile_Serialize[];
	budget?: BudgetLimits_Serialize;
	plugins?: PluginSetting[];
	failOn?: Record<string, unknown>;
}) {
	let profiles: ProviderProfile_Serialize[] = seed?.profiles ? seed.profiles.map((p) => ({ ...p })) : [];
	let budget: BudgetLimits_Serialize = seed?.budget ?? { dailyUsd: null, monthlyUsd: null };
	let plugins: PluginSetting[] = seed?.plugins ?? [
		{ id: "phone", enabled: false },
		{ id: "memory", enabled: false },
		{ id: "schedule", enabled: false },
	];

	const controller = installInvokeMock((cmd, args) => {
		if (seed?.failOn && cmd in seed.failOn) {
			throw seed.failOn[cmd];
		}
		switch (cmd) {
			case "list_profiles":
				return profiles.map((p) => ({ ...p }));
			case "save_profile": {
				const profile = args?.profile as ProviderProfile_Serialize;
				const next: ProviderProfile_Serialize = {
					...profile,
					baseUrl: profile.baseUrl ?? null,
				};
				profiles = [
					...profiles
						.filter((p) => p.id !== next.id)
						.map((p) => (next.isDefault ? { ...p, isDefault: false } : p)),
					next,
				];
				return null;
			}
			case "delete_profile": {
				const id = String(args?.id ?? "");
				profiles = profiles.filter((p) => p.id !== id);
				return null;
			}
			case "get_budget_limits":
				return { ...budget };
			case "set_budget_limits": {
				const limits = args?.limits as BudgetLimits_Serialize;
				budget = { dailyUsd: limits.dailyUsd ?? null, monthlyUsd: limits.monthlyUsd ?? null };
				return null;
			}
			case "list_plugins":
				return plugins.map((p) => ({ ...p }));
			case "set_plugin_enabled": {
				const id = String(args?.id ?? "");
				const enabled = Boolean(args?.enabled);
				plugins = plugins.map((p) => (p.id === id ? { ...p, enabled } : p));
				return null;
			}
			default:
				throw {
					code: "INTERNAL_ERROR",
					category: "INTERNAL",
					message: `Unexpected command: ${cmd}`,
					retryable: false,
				};
		}
	});

	return controller;
}

describe("SettingsPage", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("loads profiles, budget, library row, and plugins from IPC commands", async () => {
		mock = setupBackendMock({
			profiles: [
				{
					id: "p1",
					name: "메인 OpenAI",
					provider: "openai",
					baseUrl: "https://api.openai.com/v1",
					model: "gpt-4.1",
					isDefault: true,
					meta: { keySaved: true },
				},
			],
			budget: { dailyUsd: 2.5, monthlyUsd: 30 },
			plugins: [
				{ id: "phone", enabled: false },
				{ id: "memory", enabled: true },
				{ id: "schedule", enabled: false },
			],
		});

		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(screen.getByText("메인 OpenAI")).toBeInTheDocument());
		expect(screen.getByRole("heading", { name: "공급자" })).toBeInTheDocument();
		expect(screen.getByRole("heading", { name: "서재" })).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "파일 가져오기" })).toBeInTheDocument();
		expect(screen.getByRole("heading", { name: "예산" })).toBeInTheDocument();
		expect(screen.getByLabelText("일일 한도 (USD)")).toHaveValue(2.5);
		expect(screen.getByLabelText("월간 한도 (USD)")).toHaveValue(30);
		expect(screen.getByRole("switch", { name: "메모리" })).toHaveAttribute("aria-checked", "true");
		expect(screen.getByRole("switch", { name: "폰" })).toHaveAttribute("aria-checked", "false");
	});

	it("adds, edits with write-only API key placeholder, and deletes a provider profile via IPC", async () => {
		mock = setupBackendMock();
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(screen.getByText("연결 없음")).toBeInTheDocument());

		await fireEvent.click(screen.getByRole("button", { name: "연결 추가" }));

		const nameInput = screen.getByLabelText(/이름/);
		const modelInput = screen.getByLabelText(/모델/);
		const keyInput = screen.getByLabelText("API 키");

		expect(keyInput).toHaveAttribute("type", "password");
		expect(keyInput).toHaveValue("");
		expect(keyInput).toHaveAttribute("placeholder", "저장된 키 없음 — 키를 붙여 넣으세요");

		await fireEvent.input(nameInput, { target: { value: "내 Claude" } });
		await fireEvent.change(screen.getByLabelText("공급자"), { target: { value: "anthropic" } });
		await fireEvent.input(modelInput, { target: { value: "claude-sonnet-4-6" } });
		await fireEvent.input(keyInput, { target: { value: "sk-ant-secret-123" } });

		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(screen.getByText("내 Claude")).toBeInTheDocument());

		const saveCall = mock.calls.find((c) => c.cmd === "save_profile");
		expect(saveCall).toBeDefined();
		expect(saveCall?.args?.apiKey).toBe("sk-ant-secret-123");
		expect((saveCall?.args?.profile as ProviderProfile_Serialize).meta).toEqual({ keySaved: true });

		// Re-open editor: key must never be displayed back, placeholder indicates saved key
		await fireEvent.click(screen.getByRole("button", { name: "편집" }));
		const editKeyInput = screen.getByLabelText("API 키", { selector: "input" });
		expect(editKeyInput).toHaveValue("");
		expect(editKeyInput).toHaveAttribute("placeholder", "저장된 키 있음 — 변경하려면 새 키 입력");
		expect(screen.queryByDisplayValue("sk-ant-secret-123")).toBeNull();

		// Save without touching API key -> sends apiKey: null
		await fireEvent.input(screen.getByLabelText(/이름/), { target: { value: "내 Claude 2" } });
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));
		await waitFor(() => expect(screen.getByText("내 Claude 2")).toBeInTheDocument());

		const saveCalls = mock.calls.filter((c) => c.cmd === "save_profile");
		expect(saveCalls[1]?.args?.apiKey).toBeNull();
		expect((saveCalls[1]?.args?.profile as ProviderProfile_Serialize).meta).toEqual({ keySaved: true });

		// Re-open and clear saved key -> sends apiKey: ""
		await fireEvent.click(screen.getByRole("button", { name: "편집" }));
		await fireEvent.click(screen.getByRole("button", { name: "키 삭제" }));
		expect(screen.getByLabelText("API 키", { selector: "input" })).toHaveAttribute(
			"placeholder",
			"저장된 키 없음 — 키를 붙여 넣으세요",
		);
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));
		await waitFor(() => expect(screen.getByText("키 없음")).toBeInTheDocument());

		const allSaves = mock.calls.filter((c) => c.cmd === "save_profile");
		expect(allSaves[2]?.args?.apiKey).toBe("");
		expect((allSaves[2]?.args?.profile as ProviderProfile_Serialize).meta).toEqual({ keySaved: false });

		// Delete profile via confirmation dialog
		await fireEvent.click(screen.getByRole("button", { name: "삭제" }));
		await waitFor(() => expect(screen.getByText("연결 삭제")).toBeInTheDocument());
		const confirmButtons = screen.getAllByRole("button", { name: "삭제" });
		await fireEvent.click(confirmButtons[confirmButtons.length - 1]);

		await waitFor(() => expect(screen.getByText("연결 없음")).toBeInTheDocument());
		expect(mock.calls.some((c) => c.cmd === "delete_profile")).toBe(true);
	});

	it("updates budget limits and toggles core plugins via IPC", async () => {
		mock = setupBackendMock();
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "list_plugins")).toBe(true));

		await fireEvent.change(screen.getByLabelText("일일 한도 (USD)"), { target: { value: "5" } });
		await fireEvent.change(screen.getByLabelText("월간 한도 (USD)"), { target: { value: "50" } });

		await waitFor(() => expect(get(store.state).budget).toEqual({ dailyUsd: 5, monthlyUsd: 50 }));
		expect(mock.calls.filter((c) => c.cmd === "set_budget_limits").at(-1)?.args).toEqual({
			limits: { dailyUsd: 5, monthlyUsd: 50 },
		});

		const memorySwitch = screen.getByRole("switch", { name: "메모리" });
		await fireEvent.click(memorySwitch);
		await waitFor(() => expect(memorySwitch).toHaveAttribute("aria-checked", "true"));
		expect(mock.calls.find((c) => c.cmd === "set_plugin_enabled")?.args).toEqual({
			id: "memory",
			enabled: true,
		});
	});

	it("shows an error toast when an IPC command fails", async () => {
		mock = setupBackendMock({
			failOn: {
				set_plugin_enabled: {
					code: "INVALID_INPUT",
					category: "VALIDATION",
					message: "플러그인 상태를 바꿀 수 없습니다",
					retryable: false,
				},
			},
		});
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "list_plugins")).toBe(true));

		const phoneSwitch = screen.getByRole("switch", { name: "폰" });
		await fireEvent.click(phoneSwitch);

		await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("플러그인 상태를 바꿀 수 없습니다"));
		expect(phoneSwitch).toHaveAttribute("aria-checked", "false");
	});

	it("supports injecting a fake SettingsRepository without IPC", async () => {
		const fake = createFakeSettingsStore({
			budget: { dailyUsd: 3, monthlyUsd: null },
		});
		render(SettingsPage, { props: { store: fake } });

		expect(screen.getByLabelText("일일 한도 (USD)")).toHaveValue(3);
		const scheduleSwitch = screen.getByRole("switch", { name: "스케줄" });
		await fireEvent.click(scheduleSwitch);
		await waitFor(() => expect(get(fake.state).plugins.find((p) => p.id === "schedule")?.enabled).toBe(true));
	});
});
