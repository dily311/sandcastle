import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ChatView from "$/features/scene/ChatView.svelte";
import { createIpcSceneBackend, createSceneStore } from "$/features/scene/sceneStore.svelte";
import type {
	Chapter,
	Diary,
	MemoryRow,
	OpenItem,
	Person,
	PluginSetting,
	SceneEvent_Serialize,
	StoryInfo_Serialize,
} from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { createIpcMemoryBackend } from "./memoryBackend";
import { createMemoryStore } from "./memoryStore.svelte";

interface MemoryMockSeed {
	memoryEnabled?: boolean;
	diariesByPerson?: Record<string, Diary[]>;
	openItems?: OpenItem[];
	chapters?: Chapter[];
	usedMemoryBySeq?: Record<string, MemoryRow[]>;
	onWriteDiary?: (args: Record<string, unknown> | undefined) => Diary | Promise<Diary>;
}

function setupMemoryMock(seed: MemoryMockSeed = {}) {
	const stories: StoryInfo_Serialize[] = [
		{
			id: "story-bookstore",
			title: "비 오는 날의 서점",
			pinned: false,
			persona: "persona-me",
			people: ["char-yuna", "char-minji"],
			preset: null,
			profile: "profile-main",
		},
	];
	const people: Person[] = [
		{ id: "persona-me", kind: "persona", name: "나", card: {}, meta: {} },
		{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
		{ id: "char-minji", kind: "character", name: "민지", card: {}, meta: {} },
	];
	const events: SceneEvent_Serialize[] = [
		{
			story: "story-bookstore",
			seq: "1",
			at: "2026-12-13T09:00:00Z",
			realAt: "2026-12-13T09:00:00Z",
			channel: "scene",
			kind: "message",
			actor: "char-yuna",
			place: null,
			body: "서점 앞에서 우산을 접으며 유나가 웃었다.",
			meta: {},
			deleted: false,
			hidden: false,
			candidateCount: 1,
			chosenIndex: 0,
		},
		{
			story: "story-bookstore",
			seq: "2",
			at: "2026-12-13T09:05:00Z",
			realAt: "2026-12-13T09:05:00Z",
			channel: "scene",
			kind: "message",
			actor: "persona-me",
			place: null,
			body: "토요일 세 시에 서점 앞에서 다시 보자.",
			meta: {},
			deleted: false,
			hidden: false,
			candidateCount: 1,
			chosenIndex: 0,
		},
		{
			story: "story-bookstore",
			seq: "3",
			at: "2026-12-13T09:10:00Z",
			realAt: "2026-12-13T09:10:00Z",
			channel: "scene",
			kind: "message",
			actor: "char-yuna",
			place: null,
			body: "응, 꼭 기억할게. 빨간 목도리도 봐 두자.",
			meta: {},
			deleted: false,
			hidden: false,
			candidateCount: 1,
			chosenIndex: 0,
		},
	];

	const plugins: PluginSetting[] = [
		{ id: "memory", enabled: seed.memoryEnabled ?? true },
		{ id: "phone", enabled: false },
	];

	const diariesByPerson: Record<string, Diary[]> = {};
	for (const [person, list] of Object.entries(seed.diariesByPerson ?? {})) {
		diariesByPerson[person] = list.map((d) => ({ ...d }));
	}
	let openItems: OpenItem[] = (seed.openItems ?? []).map((item) => ({ ...item }));
	let chapters: Chapter[] = (seed.chapters ?? []).map((ch) => ({ ...ch }));
	const usedMemoryBySeq: Record<string, MemoryRow[]> = {};
	for (const [seq, rows] of Object.entries(seed.usedMemoryBySeq ?? {})) {
		usedMemoryBySeq[seq] = rows.map((r) => ({ ...r }));
	}

	const controller = installInvokeMock(async (cmd, args) => {
		switch (cmd) {
			case "list_stories":
				return stories.map((s) => ({ ...s, people: [...s.people] }));
			case "list_people":
				return people.map((p) => ({ ...p }));
			case "load_story_page":
				return { events: events.map((e) => ({ ...e })), nextBefore: null };
			case "list_scene":
				return events.map((e) => ({ ...e }));
			case "list_bookmarks":
				return [];
			case "list_plugins":
				return plugins.map((p) => ({ ...p }));
			case "list_diaries": {
				const person = String(args?.person ?? "");
				return (diariesByPerson[person] ?? []).map((d) => ({ ...d }));
			}
			case "write_diary_now": {
				const story = String(args?.story ?? "");
				const person = String(args?.person ?? "");
				const day = String(args?.day ?? "");
				const diary = seed.onWriteDiary
					? await seed.onWriteDiary(args)
					: {
							story,
							person,
							day,
							text: `Written diary for ${person} on ${day}.`,
							sourceKey: "src-new",
							pinned: false,
							edited: false,
						};
				diariesByPerson[person] = [
					diary,
					...(diariesByPerson[person] ?? []).filter((d) => d.day !== diary.day),
				];
				return { ...diary };
			}
			case "edit_diary": {
				const person = String(args?.person ?? "");
				const day = String(args?.day ?? "");
				const text = String(args?.text ?? "");
				diariesByPerson[person] = (diariesByPerson[person] ?? []).map((d) =>
					d.day === day ? { ...d, text } : d,
				);
				return null;
			}
			case "pin_diary":
				return null;
			case "add_memory_note":
				return "99";
			case "list_open_items":
				return openItems.map((i) => ({ ...i }));
			case "close_open_item": {
				const id = String(args?.id ?? "");
				openItems = openItems.filter((item) => item.id !== id);
				return "100";
			}
			case "chapters":
				return chapters.map((c) => ({ ...c }));
			case "split_chapter": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const title = String(args?.title ?? "");
				chapters = [...chapters.filter((c) => c.seq !== seq), { story, seq, title }];
				return seq;
			}
			case "rename_chapter": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const title = String(args?.title ?? "");
				chapters = chapters.map((c) => (c.story === story && c.seq === seq ? { ...c, title } : c));
				return seq;
			}
			case "used_memory": {
				const seq = String(args?.seq ?? "");
				return (usedMemoryBySeq[seq] ?? []).map((r) => ({ ...r }));
			}
			case "edit_memory_item":
			case "suppress_memory_item":
				return null;
			default:
				throw {
					code: "INTERNAL_ERROR",
					category: "INTERNAL",
					message: `Unexpected command: ${cmd}`,
					retryable: false,
				};
		}
	});

	return { controller };
}

describe("Memory side panel (D-7) & Used memory dialog (D-8)", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("hides the memory side panel and memory menu entries when the memory plugin is off", async () => {
		const { controller } = setupMemoryMock({ memoryEnabled: false });
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/서점 앞에서 우산을 접으며/)).toBeInTheDocument());
		await waitFor(() => expect(memory.pluginLoaded).toBe(true));

		expect(screen.queryByRole("region", { name: "기억 패널" })).toBeNull();
		expect(screen.queryByRole("tab", { name: "메모리" })).toBeNull();

		const aiMsg = document.getElementById("msg-story-bookstore-3") as HTMLElement;
		await fireEvent.click(within(aiMsg).getByRole("button", { name: "더 보기" }));
		expect(screen.queryByRole("menuitem", { name: "여기서 챕터 나누기" })).toBeNull();
		expect(screen.queryByRole("menuitem", { name: "이번에 쓴 기억" })).toBeNull();
	});

	it("renders English diary entries per person, edits/pins, and jumps to the quoted message on quote click", async () => {
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			diariesByPerson: {
				"char-yuna": [
					{
						story: "story-bookstore",
						person: "char-yuna",
						day: "2026-12-13",
						text: 'Met at the bookstore in the rain. Agreed when they said "토요일 세 시에 서점 앞에서 다시 보자." [event seq: 2].',
						sourceKey: "k1",
						pinned: false,
						edited: false,
					},
				],
				"char-minji": [
					{
						story: "story-bookstore",
						person: "char-minji",
						day: "2026-12-13",
						text: "Minji stayed at home reading.",
						sourceKey: "k2",
						pinned: false,
						edited: false,
					},
				],
			},
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		await fireEvent.click(await screen.findByRole("tab", { name: "메모리" }));
		const panel = await screen.findByRole("region", { name: "기억 패널" });
		await waitFor(() =>
			expect(within(panel).getByText(/Met at the bookstore in the rain\./)).toBeInTheDocument(),
		);
		expect(within(panel).getByText("EN")).toBeInTheDocument();

		const targetMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		const scrollSpy = vi.fn();
		targetMsg.scrollIntoView = scrollSpy;

		const quoteBtn = within(panel).getByRole("button", { name: "메시지 #2 원문으로 이동" });
		await fireEvent.click(quoteBtn);

		await waitFor(() => expect(scrollSpy).toHaveBeenCalledTimes(1));
		expect(targetMsg.classList.contains("jumped")).toBe(true);

		// Pin diary via IPC
		await fireEvent.click(within(panel).getByRole("button", { name: "일기 고정" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "pin_diary")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "pin_diary")?.args).toEqual({
			story: "story-bookstore",
			person: "char-yuna",
			day: "2026-12-13",
			pinned: true,
		});

		// Edit diary via IPC
		await fireEvent.click(within(panel).getByRole("button", { name: "일기 수정" }));
		const textarea = within(panel).getByLabelText("2026-12-13 일기 내용");
		await fireEvent.input(textarea, { target: { value: "Edited English diary line." } });
		await fireEvent.click(within(panel).getByRole("button", { name: "저장" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "edit_diary")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "edit_diary")?.args).toEqual({
			story: "story-bookstore",
			person: "char-yuna",
			day: "2026-12-13",
			text: "Edited English diary line.",
		});

		// Switch person tab to Minji
		await fireEvent.click(within(panel).getByRole("radio", { name: "민지" }));
		await waitFor(() =>
			expect(within(panel).getByText("Minji stayed at home reading.")).toBeInTheDocument(),
		);
		expect(
			controller.calls.some(
				(c) => c.cmd === "list_diaries" && c.args?.story === "story-bookstore" && c.args?.person === "char-minji",
			),
		).toBe(true);
	});

	it("sends write_diary_now strictly once with one requestId on rapid double click and disables button in flight", async () => {
		let resolveWrite: ((d: Diary) => void) | null = null;
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			diariesByPerson: { "char-yuna": [] },
			onWriteDiary: () =>
				new Promise<Diary>((resolve) => {
					resolveWrite = resolve;
				}),
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		await fireEvent.click(await screen.findByRole("tab", { name: "메모리" }));
		const panel = await screen.findByRole("region", { name: "기억 패널" });
		expect(within(panel).getByText("유료 · 1회 호출")).toBeInTheDocument();

		const writeBtn = within(panel).getByRole("button", { name: /오늘 일기 쓰기/ });
		await fireEvent.click(writeBtn);
		await fireEvent.click(writeBtn);

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "write_diary_now")).toHaveLength(1));
		expect(writeBtn).toBeDisabled();

		const callArgs = controller.calls.find((c) => c.cmd === "write_diary_now")?.args;
		expect(callArgs?.story).toBe("story-bookstore");
		expect(callArgs?.person).toBe("char-yuna");
		expect(callArgs?.day).toBe("2026-12-13");
		expect(typeof callArgs?.requestId).toBe("string");
		expect(String(callArgs?.requestId).length).toBeGreaterThan(10);

		resolveWrite!({
			story: "story-bookstore",
			person: "char-yuna",
			day: "2026-12-13",
			text: 'Fresh English diary entry quoting "응, 꼭 기억할게." [event seq: 3].',
			sourceKey: "k-fresh",
			pinned: false,
			edited: false,
		});

		await waitFor(() => expect(writeBtn).not.toBeDisabled());
		await waitFor(() =>
			expect(within(panel).getByText(/Fresh English diary entry/)).toBeInTheDocument(),
		);
		expect(controller.calls.filter((c) => c.cmd === "write_diary_now")).toHaveLength(1);
	});

	it("renders open items from IPC and calls close_open_item when closing an item", async () => {
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			openItems: [
				{
					id: "p1",
					text: "Saturday 3pm bookstore meetup",
					seq: "2",
					at: "2026-12-13T09:05:00Z",
				},
			],
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		await fireEvent.click(await screen.findByRole("tab", { name: "메모리" }));
		const panel = await screen.findByRole("region", { name: "기억 패널" });
		await fireEvent.click(within(panel).getByRole("tab", { name: "열린 일" }));

		await waitFor(() =>
			expect(within(panel).getByText("Saturday 3pm bookstore meetup")).toBeInTheDocument(),
		);
		expect(
			controller.calls.some(
				(c) => c.cmd === "list_open_items" && c.args?.story === "story-bookstore" && c.args?.persona === "persona-me",
			),
		).toBe(true);

		const closeBtn = within(panel).getByRole("button", { name: /열린 일 닫기/ });
		await fireEvent.click(closeBtn);

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "close_open_item")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "close_open_item")?.args).toEqual({
			story: "story-bookstore",
			persona: "persona-me",
			id: "p1",
		});
		await waitFor(() => expect(within(panel).queryByText("Saturday 3pm bookstore meetup")).toBeNull());
	});

	it("splits a chapter from the message menu and renames/jumps chapters in the 목차 tab", async () => {
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			chapters: [{ story: "story-bookstore", seq: "1", title: "비 오는 아침" }],
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/토요일 세 시에 서점 앞에서/)).toBeInTheDocument());

		// Split chapter at message #2 via message menu
		const msg2 = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		await fireEvent.click(within(msg2).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "여기서 챕터 나누기" }));

		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});
		const titleInput = within(dialog).getByLabelText("챕터 제목");
		await fireEvent.input(titleInput, { target: { value: "서점 약속" } });
		await fireEvent.click(within(dialog).getByRole("button", { name: "나누기" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "split_chapter")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "split_chapter")?.args).toEqual({
			story: "story-bookstore",
			seq: "2",
			title: "서점 약속",
		});

		const panel = screen.getByRole("region", { name: "기억 패널" });
		await waitFor(() => expect(within(panel).getByRole("button", { name: /2장 · 서점 약속/ })).toBeInTheDocument());

		// Clicking chapter jumps to the message
		const scrollSpy = vi.fn();
		msg2.scrollIntoView = scrollSpy;
		await fireEvent.click(within(panel).getByRole("button", { name: /2장 · 서점 약속/ }));
		await waitFor(() => expect(scrollSpy).toHaveBeenCalledTimes(1));
		expect(msg2.classList.contains("jumped")).toBe(true);

		// Rename first chapter inline
		const renameButtons = within(panel).getAllByRole("button", { name: "챕터 제목 고치기" });
		await fireEvent.click(renameButtons[0]);
		const renameInput = within(panel).getByLabelText("챕터 새 제목");
		await fireEvent.input(renameInput, { target: { value: "우산 아래 첫 만남" } });
		await fireEvent.click(within(panel).getByRole("button", { name: "저장" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "rename_chapter")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "rename_chapter")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
			title: "우산 아래 첫 만남",
		});
		await waitFor(() =>
			expect(within(panel).getByRole("button", { name: /1장 · 우산 아래 첫 만남/ })).toBeInTheDocument(),
		);
	});

	it("opens UsedMemoryDialog from an AI message menu calling used_memory, renders rows, and hides it on user messages", async () => {
		const rows: MemoryRow[] = [
			{
				id: "2",
				label: "p1",
				reason: "open item",
				text: "Saturday 3pm bookstore meetup",
			},
			{
				id: "2026-12-12",
				label: "2026-12-12",
				reason: "diary",
				text: "Yuna thought about buying a red scarf.",
			},
		];
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			usedMemoryBySeq: { "3": rows },
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/빨간 목도리도 봐 두자/)).toBeInTheDocument());

		// User message (#2) must not show "이번에 쓴 기억"
		const userMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		await fireEvent.click(within(userMsg).getByRole("button", { name: "더 보기" }));
		expect(screen.queryByRole("menuitem", { name: "이번에 쓴 기억" })).toBeNull();
		await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

		// AI message (#3) shows "이번에 쓴 기억" and opens the dialog
		const aiMsg = document.getElementById("msg-story-bookstore-3") as HTMLElement;
		await fireEvent.click(within(aiMsg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "이번에 쓴 기억" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "used_memory")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "used_memory")?.args).toEqual({
			story: "story-bookstore",
			seq: "3",
		});

		const dialog = await waitFor(() => {
			const el = document.querySelector("dialog[open]");
			expect(el).not.toBeNull();
			return el as HTMLElement;
		});
		expect(within(dialog).getByText("이번에 쓴 기억")).toBeInTheDocument();
		expect(within(dialog).getByText("사용한 기억 2건")).toBeInTheDocument();
		expect(within(dialog).getByText("open item")).toBeInTheDocument();
		expect(within(dialog).getByText("Saturday 3pm bookstore meetup")).toBeInTheDocument();
		expect(within(dialog).getByText("diary")).toBeInTheDocument();
		expect(within(dialog).getByText("Yuna thought about buying a red scarf.")).toBeInTheDocument();
	});

	it("shows pinned/edited from list_diaries rows and updates them after pin and edit", async () => {
		const yunaDiaries: Diary[] = [
			{
				story: "story-bookstore",
				person: "char-yuna",
				day: "2026-12-13",
				text: "Normal newer day without backend flags.",
				sourceKey: "k-new",
				pinned: false,
				edited: false,
			},
			{
				story: "story-bookstore",
				person: "char-yuna",
				day: "2026-12-12",
				text: "Backend pinned and edited entry.",
				sourceKey: "k-old",
				pinned: true,
				edited: true,
			},
		];
		const minjiDiaries: Diary[] = [
			{
				story: "story-bookstore",
				person: "char-minji",
				day: "2026-12-13",
				text: "Minji diary without backend flags.",
				sourceKey: "k-minji",
				pinned: false,
				edited: false,
			},
		];

		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			diariesByPerson: {
				"char-yuna": yunaDiaries,
				"char-minji": minjiDiaries,
			},
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		await fireEvent.click(await screen.findByRole("tab", { name: "메모리" }));
		const panel = await screen.findByRole("region", { name: "기억 패널" });
		await waitFor(() => expect(within(panel).getByText("Backend pinned and edited entry.")).toBeInTheDocument());

		// Backend pinned entry is sorted first and displays both badges immediately
		const cards = panel.querySelectorAll(".diary-card");
		expect(cards).toHaveLength(2);
		expect(within(cards[0] as HTMLElement).getByText("2026-12-12")).toBeInTheDocument();
		expect(within(cards[0] as HTMLElement).getByText("고정됨")).toBeInTheDocument();
		expect(within(cards[0] as HTMLElement).getByText("수정됨")).toBeInTheDocument();

		// Minji has no flags yet; pin and edit
		await fireEvent.click(within(panel).getByRole("radio", { name: "민지" }));
		await waitFor(() => expect(within(panel).getByText("Minji diary without backend flags.")).toBeInTheDocument());
		expect(within(panel).queryByText("고정됨")).toBeNull();
		expect(within(panel).queryByText("수정됨")).toBeNull();

		await fireEvent.click(within(panel).getByRole("button", { name: "일기 고정" }));
		await waitFor(() => expect(within(panel).getByText("고정됨")).toBeInTheDocument());

		await fireEvent.click(within(panel).getByRole("button", { name: "일기 수정" }));
		await fireEvent.input(within(panel).getByLabelText("2026-12-13 일기 내용"), {
			target: { value: "Minji locally edited diary." },
		});
		await fireEvent.click(within(panel).getByRole("button", { name: "저장" }));
		await waitFor(() => expect(within(panel).getByText("수정됨")).toBeInTheDocument());
	});

	it("G1: UsedMemoryDialog lets user immediately edit and suppress polluted 3-layer memory rows", async () => {
		const { controller } = setupMemoryMock({
			memoryEnabled: true,
			usedMemoryBySeq: {
				"3": [
					{
						id: "character_memories:mem-bad-1",
						label: "유나 · mood",
						reason: "character_memory",
						text: "Polluted status bar leak",
					},
					{
						id: "world_facts:fact-1",
						label: "부산 여행",
						reason: "world_tracker",
						text: "Wrong date Dec 30",
					},
				],
			},
		});
		mock = controller;

		const scene = createSceneStore(() => createIpcSceneBackend());
		const memory = createMemoryStore(() => createIpcMemoryBackend());
		render(ChatView, { props: { store: scene, memory } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/빨간 목도리도 봐 두자/)).toBeInTheDocument());
		const aiMsg = document.getElementById("msg-story-bookstore-3") as HTMLElement;

		await fireEvent.click(within(aiMsg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "이번에 쓴 기억" }));

		const dialog = await waitFor(() => document.querySelector("dialog[open]") as HTMLElement);
		await waitFor(() => expect(within(dialog).getByText("Polluted status bar leak")).toBeInTheDocument());

		// Immediately suppress the polluted character memory row
		const suppressBtns = within(dialog).getAllByRole("button", { name: "숨기기" });
		await fireEvent.click(suppressBtns[0]);
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "suppress_memory_item")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "suppress_memory_item")?.args).toEqual({
			story: "story-bookstore",
			table: "character_memories",
			id: "mem-bad-1",
		});
		await waitFor(() => expect(within(dialog).getByText("숨김됨")).toBeInTheDocument());

		// Immediately edit the world fact row in place
		const editBtn = within(dialog).getByRole("button", { name: "수정" });
		await fireEvent.click(editBtn);
		const input = dialog.querySelector("input") as HTMLInputElement;
		await fireEvent.input(input, { target: { value: "Fixed date Dec 15" } });
		await fireEvent.click(within(dialog).getByRole("button", { name: "저장" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "edit_memory_item")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "edit_memory_item")?.args).toEqual({
			story: "story-bookstore",
			table: "world_facts",
			id: "fact-1",
			text: "Fixed date Dec 15",
		});
		await waitFor(() => expect(within(dialog).getByText("Fixed date Dec 15")).toBeInTheDocument());
	});
});
