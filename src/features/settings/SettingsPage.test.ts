import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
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

	it("loads profiles, budget, library import row, and plugins across 1.0 settings tabs", async () => {
		mock = setupBackendMock({
			profiles: [
				{
					id: "p1",
					name: "메인 OpenAI",
					provider: "OpenAI",
					baseUrl: "https://api.openai.com/v1",
					model: "gpt-6.2-astra",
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

		const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
		await waitFor(() => expect(screen.getByText("메인 OpenAI")).toBeInTheDocument());
		expect(screen.getByRole("heading", { name: "API 키" })).toBeInTheDocument();

		await fireEvent.click(within(nav).getByRole("button", { name: "예산 관리" }));
		expect(screen.getByRole("heading", { name: "예산 관리" })).toBeInTheDocument();
		expect(screen.getByLabelText("일일 한도 (USD) 직접 입력")).toHaveValue(2.5);
		expect(screen.getByLabelText("월간 한도 (USD) 직접 입력")).toHaveValue(30);

		await fireEvent.click(within(nav).getByRole("button", { name: "코어 플러그인" }));
		expect(screen.getByRole("heading", { name: "코어 플러그인" })).toBeInTheDocument();
		expect(screen.getByRole("switch", { name: "메모리" })).toHaveAttribute("aria-checked", "true");
		expect(screen.getByRole("switch", { name: "폰" })).toHaveAttribute("aria-checked", "false");
		expect(screen.getByRole("switch", { name: "스케줄" })).toHaveAttribute("aria-checked", "false");

		await fireEvent.click(within(nav).getByRole("button", { name: "서재 가져오기" }));
		expect(screen.getByRole("heading", { name: "서재 가져오기" })).toBeInTheDocument();
		expect(screen.getByRole("button", { name: "파일 가져오기" })).toBeInTheDocument();
	});

	it("saves an OpenRouter profile with provider 'openrouter' and custom base URL", async () => {
		mock = setupBackendMock();
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(screen.getByText("연결 없음")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "연결 추가" }));

		await fireEvent.change(screen.getByLabelText("공급자"), { target: { value: "openrouter" } });
		expect(screen.getByLabelText("이름")).toHaveValue("OpenRouter");
		const baseUrlInput = screen.getByLabelText("주소 (Base URL)", { selector: "input" });
		expect(baseUrlInput).toHaveValue("https://openrouter.ai/api/v1");

		await fireEvent.input(baseUrlInput, { target: { value: "https://openrouter.ai/api/v1" } });
		await fireEvent.input(screen.getByLabelText("API 키", { selector: "input" }), { target: { value: "sk-or-test-999" } });

		// Pick a custom model via ModelPicker popover search box
		await fireEvent.click(screen.getByRole("button", { name: "모델" }));
		const searchInput = screen.getByLabelText("모델 검색");
		await fireEvent.input(searchInput, { target: { value: "anthropic/claude-sonnet-4" } });
		await fireEvent.click(screen.getByRole("option", { name: /anthropic\/claude-sonnet-4/ }));

		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "save_profile")).toBe(true));
		const saveCall = mock.calls.find((c) => c.cmd === "save_profile");
		expect(saveCall?.args?.apiKey).toBe("sk-or-test-999");
		expect(saveCall?.args?.profile).toMatchObject({
			name: "OpenRouter",
			provider: "openrouter",
			baseUrl: "https://openrouter.ai/api/v1",
			model: "anthropic/claude-sonnet-4",
			isDefault: true,
		});
	});

	it("validates Vertex AI service-account JSON upload, rejects invalid files, and saves write-only credential JSON", async () => {
		mock = setupBackendMock();
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(screen.getByText("연결 없음")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "연결 추가" }));

		await fireEvent.change(screen.getByLabelText("공급자"), { target: { value: "VertexAI" } });
		expect(screen.getByText("서비스 계정")).toBeInTheDocument();

		const saveBtn = screen.getByRole("button", { name: "저장" });
		expect(saveBtn).toBeDisabled();

		const fileInput = document.querySelector('input[type="file"]') as HTMLInputElement;
		expect(fileInput).not.toBeNull();

		// 1) Invalid JSON syntax is rejected
		const badSyntax = new File(["{not-json"], "broken.json", { type: "application/json" });
		await fireEvent.change(fileInput, { target: { files: [badSyntax] } });
		await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("JSON을 읽을 수 없음"));
		expect(saveBtn).toBeDisabled();

		// 2) JSON missing required service_account fields is rejected
		const notServiceAccount = new File(
			[JSON.stringify({ type: "authorized_user", client_email: "a@b.com" })],
			"wrong.json",
			{ type: "application/json" },
		);
		await fireEvent.change(fileInput, { target: { files: [notServiceAccount] } });
		await waitFor(() => expect(screen.getAllByRole("alert").some((el) => el.textContent?.includes("service_account"))).toBe(true));
		expect(saveBtn).toBeDisabled();

		// 3) Valid service account JSON is accepted, auto-fills project_id, and builds legacy credential string
		const validText = JSON.stringify({
			type: "service_account",
			project_id: "sandcastle-prod-42",
			client_email: "bot@sandcastle-prod-42.iam.gserviceaccount.com",
			private_key: "-----BEGIN PRIVATE KEY-----\nTEST\n-----END PRIVATE KEY-----\n",
		});
		const validFile = new File([validText], "sa-key.json", { type: "application/json" });
		await fireEvent.change(fileInput, { target: { files: [validFile] } });

		await waitFor(() => expect(screen.getByText("sa-key.json")).toBeInTheDocument());
		expect(screen.getByLabelText("프로젝트 ID", { selector: "input" })).toHaveValue("sandcastle-prod-42");

		await fireEvent.change(screen.getByLabelText("지역", { selector: "select" }), { target: { value: "us-central1" } });
		expect(saveBtn).not.toBeDisabled();

		await fireEvent.click(saveBtn);

		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "save_profile")).toBe(true));
		const saveCall = mock.calls.find((c) => c.cmd === "save_profile");
		expect(saveCall?.args?.profile).toMatchObject({
			provider: "VertexAI",
			isDefault: true,
		});
		expect(saveCall?.args?.apiKey).toBe(
			JSON.stringify({
				service_account: validText,
				location: "us-central1",
				project_id: "sandcastle-prod-42",
			}),
		);
		// Key is write-only: never displayed back and never stored in profile.meta
		expect((saveCall?.args?.profile as ProviderProfile_Serialize).meta).toEqual({ keySaved: true });
		expect(screen.queryByText(/BEGIN PRIVATE KEY/)).toBeNull();
	});

	it("keeps API keys write-only on edit and supports deleting keys and profiles", async () => {
		mock = setupBackendMock({
			profiles: [
				{
					id: "p-claude",
					name: "내 Claude",
					provider: "Anthropic",
					baseUrl: "https://api.anthropic.com",
					model: "claude-opus-5-5",
					isDefault: true,
					meta: { keySaved: true },
				},
			],
		});
		const store = createIpcSettingsStore();
		render(SettingsPage, { props: { store } });

		await waitFor(() => expect(screen.getByText("내 Claude")).toBeInTheDocument());

		await fireEvent.click(screen.getByRole("button", { name: "편집" }));
		const editKeyInput = screen.getByLabelText("API 키", { selector: "input" });
		expect(editKeyInput).toHaveValue("");
		expect(editKeyInput).toHaveAttribute("placeholder", "••••••••");

		// Save name change without touching key -> apiKey: null
		await fireEvent.input(screen.getByLabelText("이름"), { target: { value: "내 Claude 2" } });
		await fireEvent.click(screen.getByRole("button", { name: "저장" }));

		await waitFor(() => expect(mock!.calls.filter((c) => c.cmd === "save_profile")).toHaveLength(1));
		expect(mock.calls.find((c) => c.cmd === "save_profile")?.args?.apiKey).toBeNull();

		// Delete saved key -> sends apiKey: ""
		await fireEvent.click(screen.getByRole("button", { name: "키 지우기" }));
		await waitFor(() => expect(mock!.calls.filter((c) => c.cmd === "save_profile")).toHaveLength(2));
		expect(mock.calls.filter((c) => c.cmd === "save_profile")[1]?.args?.apiKey).toBe("");

		// Back to list and delete profile via confirmation dialog
		await fireEvent.click(screen.getByRole("button", { name: "API 목록으로" }));
		await waitFor(() => expect(screen.getByText("내 Claude 2")).toBeInTheDocument());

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

		const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "list_plugins")).toBe(true));

		await fireEvent.click(within(nav).getByRole("button", { name: "예산 관리" }));
		await fireEvent.change(screen.getByLabelText("일일 한도 (USD) 직접 입력"), { target: { value: "5" } });
		await fireEvent.change(screen.getByLabelText("월간 한도 (USD) 직접 입력"), { target: { value: "50" } });

		await waitFor(() => expect(get(store.state).budget).toEqual({ dailyUsd: 5, monthlyUsd: 50 }));
		expect(mock.calls.filter((c) => c.cmd === "set_budget_limits").at(-1)?.args).toEqual({
			limits: { dailyUsd: 5, monthlyUsd: 50 },
		});

		await fireEvent.click(within(nav).getByRole("button", { name: "코어 플러그인" }));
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

		const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "list_plugins")).toBe(true));

		await fireEvent.click(within(nav).getByRole("button", { name: "코어 플러그인" }));
		const phoneSwitch = screen.getByRole("switch", { name: "폰" });
		await fireEvent.click(phoneSwitch);

		await waitFor(() => expect(screen.getByRole("alert")).toHaveTextContent("플러그인 상태를 바꿀 수 없습니다"));
		expect(screen.getByRole("switch", { name: "폰" })).toHaveAttribute("aria-checked", "false");
	});

	it("supports injecting a fake SettingsRepository without IPC", async () => {
		const fake = createFakeSettingsStore({
			budget: { dailyUsd: 3, monthlyUsd: null },
		});
		render(SettingsPage, { props: { store: fake } });

		const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
		await fireEvent.click(within(nav).getByRole("button", { name: "예산 관리" }));
		expect(screen.getByLabelText("일일 한도 (USD) 직접 입력")).toHaveValue(3);

		await fireEvent.click(within(nav).getByRole("button", { name: "코어 플러그인" }));
		const scheduleSwitch = screen.getByRole("switch", { name: "스케줄" });
		await fireEvent.click(scheduleSwitch);
		await waitFor(() => expect(get(fake.state).plugins.find((p) => p.id === "schedule")?.enabled).toBe(true));
	});
});
