import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type {
	LibraryItem,
	Person,
	ProviderProfile_Serialize,
	SceneEvent_Serialize,
	StoryInfo_Serialize,
} from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import ChatView from "./ChatView.svelte";
import { createIpcSceneBackend, createSceneStore } from "./sceneStore.svelte";
import type { SceneBackend } from "./types";

interface MockSeed {
	stories?: StoryInfo_Serialize[];
	eventsByStory?: Record<string, SceneEvent_Serialize[]>;
	people?: Person[];
	presets?: LibraryItem[];
	profiles?: ProviderProfile_Serialize[];
	previewJson?: string;
	appendUserOnSend?: boolean;
}

function setupSceneMock(seed: MockSeed = {}) {
	let stories: StoryInfo_Serialize[] = seed.stories
		? seed.stories.map((s) => ({ ...s, people: [...s.people] }))
		: [
				{
					id: "story-bookstore",
					title: "비 오는 날의 서점",
					persona: "persona-me",
					people: ["char-yuna"],
					preset: null,
					profile: "profile-main",
				},
				{
					id: "story-rooftop",
					title: "옥상 벤치의 오후",
					persona: "persona-me",
					people: ["char-minji"],
					preset: null,
					profile: "profile-main",
				},
			];

	const eventsByStory: Record<string, SceneEvent_Serialize[]> = {};
	const initialEvents = seed.eventsByStory ?? {
		"story-bookstore": [
			{
				story: "story-bookstore",
				seq: "1",
				at: "2026-12-13T09:00:00Z",
				realAt: "2026-12-13T09:00:00Z",
				channel: "scene",
				kind: "message",
				actor: "char-yuna",
				place: null,
				body: "서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다.",
				meta: {},
				deleted: false,
				candidateCount: 1,
				chosenIndex: 0,
			},
		],
		"story-rooftop": [
			{
				story: "story-rooftop",
				seq: "1",
				at: "2026-12-13T08:00:00Z",
				realAt: "2026-12-13T08:00:00Z",
				channel: "scene",
				kind: "message",
				actor: "char-minji",
				place: null,
				body: "민지가 자판기에서 뽑은 따뜻한 캔을 건네며 웃었다.",
				meta: {},
				deleted: false,
				candidateCount: 1,
				chosenIndex: 0,
			},
		],
	};
	for (const [id, list] of Object.entries(initialEvents)) {
		eventsByStory[id] = list.map((e) => ({ ...e }));
	}

	const people: Person[] = seed.people ?? [
		{ id: "persona-me", kind: "persona", name: "나", card: {}, meta: {} },
		{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
		{ id: "char-minji", kind: "character", name: "민지", card: {}, meta: {} },
	];

	const presets: LibraryItem[] = seed.presets ?? [
		{ id: "preset-default", kind: "preset", name: "기본 프리셋", data: {}, raw: {}, createdAt: "2026-12-13T00:00:00Z" },
	];

	const profiles: ProviderProfile_Serialize[] = seed.profiles ?? [
		{
			id: "profile-main",
			name: "메인 OpenAI",
			provider: "openai",
			baseUrl: "https://api.openai.com/v1",
			model: "gpt-4.1",
			isDefault: true,
			meta: { keySaved: true },
		},
	];

	const previewJson =
		seed.previewJson ??
		JSON.stringify({
			chatOptions: { temperature: 0.7, maxTokens: 1024, stream: true },
			messages: [
				{ role: "system", content: "Continue the scene naturally.\n\n유나 카드 설명", token: 42 },
				{ role: "user", content: "안녕, 유나.", token: 8 },
				{ role: "assistant", content: "왔어?", token: 6 },
			],
		});

	const appendUserOnSend = seed.appendUserOnSend ?? true;

	const controller = installInvokeMock((cmd, args) => {
		switch (cmd) {
			case "list_stories":
				return stories.map((s) => ({ ...s, people: [...s.people] }));
			case "list_people":
				return people.map((p) => ({ ...p }));
			case "list_library": {
				const kind = args?.kind as string | null | undefined;
				return presets.filter((p) => !kind || p.kind === kind).map((p) => ({ ...p }));
			}
			case "list_profiles":
				return profiles.map((p) => ({ ...p }));
			case "list_scene": {
				const story = String(args?.story ?? "");
				return (eventsByStory[story] ?? []).map((e) => ({ ...e }));
			}
			case "create_story": {
				const created: StoryInfo_Serialize = {
					id: `story-${stories.length + 1}`,
					title: String(args?.title ?? ""),
					persona: (args?.persona as string | null) ?? null,
					people: Array.isArray(args?.people) ? args.people.map(String) : [],
					preset: (args?.preset as string | null) ?? null,
					profile: (args?.profile as string | null) ?? null,
				};
				stories = [created, ...stories];
				eventsByStory[created.id] = [];
				return { ...created, people: [...created.people] };
			}
			case "send": {
				const story = String(args?.story ?? "");
				const text = String(args?.text ?? "");
				const requestId = String(args?.requestId ?? "");
				if (appendUserOnSend) {
					const list = eventsByStory[story] ?? [];
					const info = stories.find((s) => s.id === story);
					const nextSeq = String(list.length + 1);
					list.push({
						story,
						seq: nextSeq,
						at: "2026-12-13T09:05:00Z",
						realAt: "2026-12-13T09:05:00Z",
						channel: "scene",
						kind: "message",
						actor: info?.persona ?? "persona-me",
						place: null,
						body: text,
						meta: {},
						deleted: false,
						candidateCount: 1,
						chosenIndex: 0,
					});
					eventsByStory[story] = list;
				}
				return { requestId };
			}
			case "cancel":
				return true;
			case "preview_prompt":
				return previewJson;
			default:
				throw {
					code: "INTERNAL_ERROR",
					category: "INTERNAL",
					message: `Unexpected command: ${cmd}`,
					retryable: false,
				};
		}
	});

	function appendAssistantReply(story: string, body: string, actor = "char-yuna"): string {
		const list = eventsByStory[story] ?? [];
		const seq = String(list.length + 1);
		list.push({
			story,
			seq,
			at: "2026-12-13T09:06:00Z",
			realAt: "2026-12-13T09:06:00Z",
			channel: "scene",
			kind: "message",
			actor,
			place: null,
			body,
			meta: {},
			deleted: false,
			candidateCount: 1,
			chosenIndex: 0,
		});
		eventsByStory[story] = list;
		return seq;
	}

	return { controller, appendAssistantReply };
}

describe("ChatView (real IPC scene screen)", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("loads stories and scene events from IPC and switches stories on click", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const storyList = screen.getByRole("complementary", { name: "이야기 목록" });
		await waitFor(() =>
			expect(within(storyList).getByRole("button", { name: /비 오는 날의 서점/ })).toBeInTheDocument(),
		);
		const log = screen.getByRole("article");
		await waitFor(() =>
			expect(within(log).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument(),
		);

		await fireEvent.click(within(storyList).getByRole("button", { name: /옥상 벤치의 오후/ }));
		await waitFor(() =>
			expect(within(log).getByText(/민지가 자판기에서 뽑은 따뜻한 캔을 건네며 웃었다/)).toBeInTheDocument(),
		);
	});

	it("calls send once with a requestId even on double Enter and ignores Shift+Enter and IME composition", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		const input = screen.getByLabelText("메시지 입력");

		await fireEvent.input(input, { target: { value: "줄바꿈 테스트" } });
		await fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
		await fireEvent.keyDown(input, { key: "Enter", isComposing: true });
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);

		await fireEvent.input(input, { target: { value: "창가 자리에 앉자." } });
		await fireEvent.keyDown(input, { key: "Enter" });
		await fireEvent.keyDown(input, { key: "Enter" });
		await fireEvent.input(input, { target: { value: "두 번째 입력" } });
		await fireEvent.keyDown(input, { key: "Enter" });

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(1));
		const sendCall = controller.calls.find((c) => c.cmd === "send");
		expect(sendCall?.args?.story).toBe("story-bookstore");
		expect(sendCall?.args?.text).toBe("창가 자리에 앉자.");
		expect(typeof sendCall?.args?.requestId).toBe("string");
		expect(String(sendCall?.args?.requestId).length).toBeGreaterThan(10);
		expect(store.streaming).toBe(true);
		expect(screen.queryByRole("button", { name: "보내기" })).toBeNull();
		expect(screen.getByRole("button", { name: "멈추기" })).toBeInTheDocument();
	});

	it("streams deltas into the typing bubble and reloads the scene on generate://done", async () => {
		const { controller, appendAssistantReply } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		const log = screen.getByRole("article");
		const input = screen.getByLabelText("메시지 입력");

		await fireEvent.input(input, { target: { value: "책 한 권 골라 줄래?" } });
		await fireEvent.keyDown(input, { key: "Enter" });

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(1));
		const requestId = String(controller.calls.find((c) => c.cmd === "send")?.args?.requestId);

		expect(screen.getByRole("status", { name: "응답 입력 중" })).toBeInTheDocument();

		controller.emitEvent("generate://delta", { requestId, delta: "잠깐만, " });
		await tick();
		expect(screen.queryByRole("status", { name: "응답 입력 중" })).toBeNull();
		expect(within(log).getByText(/잠깐만,/)).toBeInTheDocument();

		controller.emitEvent("generate://delta", { requestId, delta: "이 책 어때?" });
		await tick();
		expect(within(log).getByText(/잠깐만, 이 책 어때\?/)).toBeInTheDocument();

		const listCallsBeforeDone = controller.calls.filter((c) => c.cmd === "list_scene").length;
		const savedReply = "잠깐만, 이 책 어때? (저장된 최종 답장)";
		const seq = appendAssistantReply("story-bookstore", savedReply);

		controller.emitEvent("generate://done", { requestId, state: "completed", seq });

		await waitFor(() => expect(store.streaming).toBe(false));
		await waitFor(() =>
			expect(controller.calls.filter((c) => c.cmd === "list_scene").length).toBeGreaterThan(listCallsBeforeDone),
		);
		expect(within(log).getByText(savedReply)).toBeInTheDocument();
		expect(within(log).getByText("책 한 권 골라 줄래?")).toBeInTheDocument();
	});

	it("calls cancel with the active requestId and shows cancelled draft state while keeping user line", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		const log = screen.getByRole("article");
		const input = screen.getByLabelText("메시지 입력");

		await fireEvent.input(input, { target: { value: "조금만 기다려 줘." } });
		await fireEvent.keyDown(input, { key: "Enter" });

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(1));
		const requestId = String(controller.calls.find((c) => c.cmd === "send")?.args?.requestId);

		controller.emitEvent("generate://delta", { requestId, delta: "흐음, 그러니까…" });
		await tick();

		const cancelBtn = screen.getByRole("button", { name: "멈추기" });
		await fireEvent.click(cancelBtn);

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "cancel")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "cancel")?.args).toEqual({ requestId });

		controller.emitEvent("generate://done", { requestId, state: "cancelled", seq: null });

		await waitFor(() => expect(store.streaming).toBe(false));
		expect(within(log).getByText("조금만 기다려 줘.")).toBeInTheDocument();
		expect(within(log).getByText("· 멈춤")).toBeInTheDocument();
		expect(within(log).getByText(/흐음, 그러니까…/)).toBeInTheDocument();
	});

	it("shows failed draft state and keeps user line when generation fails", async () => {
		const { controller } = setupSceneMock({ appendUserOnSend: false });
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		const log = screen.getByRole("article");
		const input = screen.getByLabelText("메시지 입력");

		await fireEvent.input(input, { target: { value: "연결이 끊겨도 남을까?" } });
		await fireEvent.keyDown(input, { key: "Enter" });

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(1));
		const requestId = String(controller.calls.find((c) => c.cmd === "send")?.args?.requestId);

		controller.emitEvent("generate://done", { requestId, state: "failed", seq: null });

		await waitFor(() => expect(store.streaming).toBe(false));
		expect(within(log).getByText("연결이 끊겨도 남을까?")).toBeInTheDocument();
		expect(within(log).getByText("· 실패")).toBeInTheDocument();
	});

	it("creates a new story via the dialog calling create_story with selected ids", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "list_stories")).toBe(true));

		await fireEvent.click(screen.getByRole("button", { name: "새 이야기" }));

		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});

		await waitFor(() => expect(within(dialog).getByLabelText(/제목/)).toBeInTheDocument());

		await fireEvent.input(within(dialog).getByLabelText(/제목/), { target: { value: "밤바다 산책" } });
		await fireEvent.change(within(dialog).getByLabelText(/페르소나/), { target: { value: "persona-me" } });

		// Pick two cast members via ChipPicker
		await fireEvent.click(within(dialog).getByRole("button", { name: "출연진에 추가" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "유나" }));

		await fireEvent.click(within(dialog).getByRole("button", { name: "출연진에 추가" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "민지" }));

		await fireEvent.change(within(dialog).getByLabelText(/프리셋/), { target: { value: "preset-default" } });
		await fireEvent.change(within(dialog).getByLabelText(/공급자 프로필/), { target: { value: "profile-main" } });

		await fireEvent.click(within(dialog).getByRole("button", { name: "만들기" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "create_story")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "create_story")?.args).toEqual({
			title: "밤바다 산책",
			persona: "persona-me",
			people: ["char-yuna", "char-minji"],
			preset: "preset-default",
			profile: "profile-main",
		});

		await waitFor(() => expect(screen.getByRole("heading", { name: "밤바다 산책" })).toBeInTheDocument());
	});

	it("shows empty-state guidance in the new-story dialog when people and profiles are missing", async () => {
		const { controller } = setupSceneMock({ stories: [], people: [], presets: [], profiles: [] });
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("button", { name: "새 이야기 만들기" })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "새 이야기 만들기" }));

		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});

		await waitFor(() =>
			expect(within(dialog).getByText(/등록된 페르소나가 없습니다/)).toBeInTheDocument(),
		);
		expect(within(dialog).getByText(/등록된 캐릭터가 없습니다/)).toBeInTheDocument();
		expect(within(dialog).getByText(/등록된 공급자 프로필이 없습니다/)).toBeInTheDocument();
		expect(within(dialog).getByRole("button", { name: "만들기" })).toBeDisabled();
	});

	it("opens prompt preview from the scene header, calls preview_prompt, renders role-labelled messages, and never calls send", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() =>
			expect(screen.getByRole("button", { name: "보낼 프롬프트 미리보기 (무료)" })).toBeInTheDocument(),
		);

		await fireEvent.click(screen.getByRole("button", { name: "보낼 프롬프트 미리보기 (무료)" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "preview_prompt")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "preview_prompt")?.args).toEqual({
			story: "story-bookstore",
		});
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);

		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});

		expect(within(dialog).getByText(/보낼 프롬프트 \(미리보기 · 무료\)/)).toBeInTheDocument();
		expect(within(dialog).getByText(/AI 응답을 생성하지 않습니다/)).toBeInTheDocument();
		expect(within(dialog).getByText("시스템")).toBeInTheDocument();
		expect(within(dialog).getByText("사용자")).toBeInTheDocument();
		expect(within(dialog).getByText("AI")).toBeInTheDocument();
		expect(within(dialog).getByText(/Continue the scene naturally/)).toBeInTheDocument();
		expect(within(dialog).getByText("안녕, 유나.")).toBeInTheDocument();
		expect(within(dialog).getByText("왔어?")).toBeInTheDocument();
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);
	});

	it("supports injecting a fake SceneBackend without IPC", async () => {
		const fakeBackend: SceneBackend = {
			async listStories() {
				return [
					{
						id: "fake-1",
						title: "가짜 이야기",
						lastLine: "",
						at: null,
						persona: "p1",
						people: ["c1"],
						preset: null,
						profile: null,
					},
				];
			},
			async createStory(input) {
				return {
					id: "fake-2",
					title: input.title,
					lastLine: "",
					at: null,
					persona: input.persona,
					people: input.people,
					preset: input.preset,
					profile: input.profile,
				};
			},
			async loadStoryOptions() {
				return { personas: [], cast: [], presets: [], profiles: [] };
			},
			async loadEvents() {
				return [
					{
						story: "fake-1",
						seq: 1,
						at: Date.now(),
						actor: { id: "c1", name: "유나" },
						kind: "assistant",
						body: "가짜 백엔드 메시지",
					},
				];
			},
			async send() {},
			async cancel() {
				return true;
			},
			async previewPrompt() {
				return { messages: [] };
			},
		};

		const store = createSceneStore(fakeBackend);
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("가짜 백엔드 메시지")).toBeInTheDocument());
	});
});
