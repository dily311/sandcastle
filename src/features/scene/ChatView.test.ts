import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
	Bookmark_Serialize,
	Branch_Serialize,
	LibraryItem,
	Person,
	ProviderProfile_Serialize,
	SceneEvent_Serialize,
	StoryInfo_Serialize,
} from "$/ipc/bindings";
import { installInvokeMock, type MockInvokeController } from "$shared/ipc/mock";
import { toasts } from "$shared/stores/toast.svelte";
import { ConfirmHost } from "$shared/ui";
import { panel as chatPanel } from "$/app/panel.svelte";
import Titlebar from "$/app/Titlebar.svelte";
import { theme } from "$/app/theme.svelte";
import ChatView from "./ChatView.svelte";
import { createIpcSceneBackend, createSceneStore } from "./sceneStore.svelte";
import type { SceneBackend } from "./types";

interface MockSeed {
	stories?: StoryInfo_Serialize[];
	eventsByStory?: Record<string, SceneEvent_Serialize[]>;
	candidatesByEvent?: Record<string, string[]>;
	branchesByStory?: Record<string, Branch_Serialize>;
	bookmarksByStory?: Record<string, Bookmark_Serialize[]>;
	imagePathsByEvent?: Record<string, string>;
	people?: Person[];
	presets?: LibraryItem[];
	profiles?: ProviderProfile_Serialize[];
	previewJson?: string;
	appendUserOnSend?: boolean;
	presenceByStory?: Record<string, string[]>;
	greetingsByChar?: Record<string, string[]>;
	clockByStory?: Record<
		string,
		{
			at: string;
			driver: string;
			paused: boolean;
			gap: { awayHours: number; cappedHours: number; resumeAt: string } | null;
		}
	>;
	heldDraftsByStory?: Record<string, Array<{ id: string; story: string; draft: string; heldReason: string }>>;
}

function setupSceneMock(seed: MockSeed = {}) {
	let stories: StoryInfo_Serialize[] = seed.stories
		? seed.stories.map((s) => ({ ...s, people: [...s.people] }))
		: [
				{
					id: "story-bookstore",
					title: "비 오는 날의 서점",
					pinned: false,
					persona: "persona-me",
					people: ["char-yuna"],
					preset: null,
					profile: "profile-main",
				},
				{
					id: "story-rooftop",
					title: "옥상 벤치의 오후",
					pinned: false,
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
				meta: { info: { model: "gemini-test", outputTokens: 888 } },
				deleted: false,
				hidden: false,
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
				hidden: false,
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
	const candidatesByEvent: Record<string, string[]> = {};
	if (seed.candidatesByEvent) {
		for (const [key, list] of Object.entries(seed.candidatesByEvent)) {
			candidatesByEvent[key] = [...list];
		}
	}
	const branchesByStory: Record<string, Branch_Serialize> = seed.branchesByStory ? { ...seed.branchesByStory } : {};
	const bookmarksByStory: Record<string, Bookmark_Serialize[]> = {};
	if (seed.bookmarksByStory) {
		for (const [id, list] of Object.entries(seed.bookmarksByStory)) {
			bookmarksByStory[id] = list.map((b) => ({ ...b }));
		}
	}
	const imagePathsByEvent: Record<string, string> = seed.imagePathsByEvent ? { ...seed.imagePathsByEvent } : {};
	const presenceByStory: Record<string, string[]> = {};
	for (const s of stories) {
		presenceByStory[s.id] = seed.presenceByStory?.[s.id] ? [...seed.presenceByStory[s.id]] : [...s.people];
	}
	const preferences = new Map<string, Record<string, unknown>>();
	const roomCastOff = new Set<string>();
	const clockByStory = new Map(Object.entries(seed.clockByStory ?? {}));
	const heldDraftsByStory = new Map<string, Array<{ id: string; story: string; draft: string; heldReason: string }>>(
		Object.entries(seed.heldDraftsByStory ?? {}).map(([k, v]) => [k, v.map((d) => ({ ...d }))]),
	);
	let forkCounter = 0;

	const controller = installInvokeMock((cmd, args) => {
		switch (cmd) {
			case "get_story_settings":
			case "update_story_settings": {
				const id = String(args?.story);
				const story = stories.find((s) => s.id === id)!;
				const current = preferences.get(id) ?? {
					profile: story.profile, preset: story.preset, persona: story.persona, model: null,
					memo: "", authorNote: "", authorNoteDepth: 4, lorebooks: [],
					locks: { profile: !!story.profile, model: false, preset: !!story.preset, persona: true },
				};
				const patch = (args?.patch ?? {}) as Record<string, unknown>;
				const saved = { ...current, ...patch, locks: Object.assign({}, current.locks, patch.locks) };
				preferences.set(id, saved);
				return saved;
			}
			case "list_regex_scripts":
				return [];
			case "context_usage":
				return { limit: 8000, used: 100, reserved: 50, history: 80, system: 20 };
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
			case "load_story_page": {
				const story = String(args?.story ?? "");
				const before = args?.before !== null && args?.before !== undefined ? Number(args.before) : null;
				const limit = typeof args?.limit === "number" ? args.limit : 50;
				const all = (eventsByStory[story] ?? []).filter((e) => before === null || Number(e.seq) < before);
				const slice = all.slice(-limit).map((e) => ({ ...e }));
				const nextBefore = all.length > limit && slice.length > 0 ? String(slice[0].seq) : null;
				return { events: slice, nextBefore };
			}
			case "list_scene": {
				const story = String(args?.story ?? "");
				return (eventsByStory[story] ?? []).map((e) => ({ ...e }));
			}
			case "create_story": {
				const created: StoryInfo_Serialize = {
					id: `story-${stories.length + 1}`,
					title: String(args?.title ?? ""),
					pinned: false,
					persona: (args?.persona as string | null) ?? null,
					people: Array.isArray(args?.people) ? args.people.map(String) : [],
					preset: (args?.preset as string | null) ?? null,
					profile: (args?.profile as string | null) ?? null,
				};
				stories = [created, ...stories];
				const mainChar = created.people[0];
				const greetings = mainChar ? seed.greetingsByChar?.[mainChar] : undefined;
				if (greetings?.length) {
					candidatesByEvent[`${created.id}:1`] = [...greetings];
					eventsByStory[created.id] = [
						{
							story: created.id,
							seq: "1",
							at: "2026-12-13T09:00:00Z",
							realAt: "2026-12-13T09:00:00Z",
							channel: "scene",
							kind: "message",
							actor: mainChar,
							place: null,
							body: greetings[0],
							meta: { candidates: [...greetings], chosen: 0 },
							deleted: false,
							hidden: false,
							candidateCount: greetings.length,
							chosenIndex: 0,
						},
					];
				} else {
					eventsByStory[created.id] = [];
				}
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
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					});
					eventsByStory[story] = list;
				}
				return { requestId };
			}
			case "regenerate":
			case "swipe_generate":
			case "continue_last": {
				const requestId = String(args?.requestId ?? "");
				return { requestId };
			}
			case "edit_message": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const content = String(args?.content ?? "");
				const target = (eventsByStory[story] ?? []).find((e) => e.seq === seq);
				if (target) {
					target.body = content;
					const candidates = candidatesByEvent[`${story}:${seq}`];
					if (candidates && candidates[target.chosenIndex] !== undefined) {
						candidates[target.chosenIndex] = content;
					}
				}
				return null;
			}
			case "delete_message": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const target = (eventsByStory[story] ?? []).find((e) => e.seq === seq);
				if (target) target.deleted = true;
				return null;
			}
			case "set_message_hidden": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const hidden = Boolean(args?.hidden);
				const target = (eventsByStory[story] ?? []).find((e) => e.seq === seq);
				if (target) {
					target.hidden = hidden;
					const meta =
						target.meta && typeof target.meta === "object"
							? { ...(target.meta as Record<string, unknown>), hidden }
							: { hidden };
					target.meta = meta;
				}
				return null;
			}
			case "rename_story": {
				const story = String(args?.story ?? "");
				const title = String(args?.title ?? "");
				stories = stories.map((s) => (s.id === story ? { ...s, title } : s));
				return null;
			}
			case "pin_story": {
				const story = String(args?.story ?? "");
				const pinned = Boolean(args?.pinned);
				stories = stories
					.map((s) => (s.id === story ? { ...s, pinned } : s))
					.sort((a, b) => Number(b.pinned) - Number(a.pinned));
				return null;
			}
			case "delete_story": {
				const story = String(args?.story ?? "");
				stories = stories.filter((s) => s.id !== story);
				delete eventsByStory[story];
				return null;
			}
			case "choose_candidate": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const index = Number(args?.index ?? 0);
				const list = eventsByStory[story] ?? [];
				const target = list.find((e) => e.seq === seq);
				if (target) {
					const candidates = candidatesByEvent[`${story}:${seq}`];
					target.chosenIndex = index;
					if (candidates && candidates[index] !== undefined) {
						target.body = candidates[index];
					}
				}
				return null;
			}
			case "fork_at": {
				const story = String(args?.story ?? "");
				const seq = Number(args?.seq ?? 0);
				forkCounter += 1;
				const newId = `story-fork-${forkCounter}`;
				const parent = stories.find((s) => s.id === story);
				const forkedInfo: StoryInfo_Serialize = {
					id: newId,
					title: parent ? `${parent.title} (분기 ${forkCounter})` : `분기 ${forkCounter}`,
					pinned: false,
					persona: parent?.persona ?? "persona-me",
					people: parent ? [...parent.people] : ["char-yuna"],
					preset: parent?.preset ?? null,
					profile: parent?.profile ?? "profile-main",
				};
				stories = [forkedInfo, ...stories];
				const prefix = (eventsByStory[story] ?? [])
					.filter((e) => Number(e.seq) <= seq)
					.map((e) => ({ ...e, story: newId }));
				eventsByStory[newId] = prefix;
				return newId;
			}
			case "list_branches": {
				const story = String(args?.story ?? "");
				if (branchesByStory[story]) return branchesByStory[story];
				return {
					id: story,
					forkSeq: null,
					preview: eventsByStory[story]?.at(-1)?.body ?? null,
					children: [],
				};
			}
			case "add_image": {
				const story = String(args?.story ?? "");
				const fileName = String(args?.fileName ?? "image.png");
				const list = eventsByStory[story] ?? [];
				const info = stories.find((s) => s.id === story);
				const seq = String(list.length + 1);
				const ext = fileName.split(".").pop()?.toLowerCase() ?? "png";
				const mime =
					ext === "jpg" || ext === "jpeg"
						? "image/jpeg"
						: ext === "webp"
							? "image/webp"
							: ext === "gif"
								? "image/gif"
								: "image/png";
				const absPath = `/mock/images/${story}/${seq}-${fileName}`;
				imagePathsByEvent[`${story}:${seq}`] = absPath;
				list.push({
					story,
					seq,
					at: "2026-12-13T09:07:00Z",
					realAt: "2026-12-13T09:07:00Z",
					channel: "scene",
					kind: "image",
					actor: info?.persona ?? "persona-me",
					place: null,
					body: "",
					meta: { path: `images/${story}/${seq}-${fileName}`, mime },
					deleted: false,
					hidden: false,
					candidateCount: 1,
					chosenIndex: 0,
				});
				eventsByStory[story] = list;
				return { seq, path: absPath, mime };
			}
			case "image_path": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const found = imagePathsByEvent[`${story}:${seq}`];
				if (!found) {
					throw {
						code: "INVALID_INPUT",
						category: "VALIDATION",
						message: "Unknown image event",
						retryable: false,
					};
				}
				return found;
			}
			case "list_bookmarks": {
				const story = String(args?.story ?? "");
				return (bookmarksByStory[story] ?? []).map((b) => ({ ...b }));
			}
			case "add_bookmark": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				const note = (args?.note as string | null | undefined) ?? null;
				const list = bookmarksByStory[story] ?? [];
				const idx = list.findIndex((b) => b.seq === seq);
				if (idx >= 0) {
					list[idx] = { ...list[idx], note };
				} else {
					list.push({ story, seq, note });
					list.sort((a, b) => Number(a.seq) - Number(b.seq));
				}
				bookmarksByStory[story] = list;
				return null;
			}
			case "remove_bookmark": {
				const story = String(args?.story ?? "");
				const seq = String(args?.seq ?? "");
				bookmarksByStory[story] = (bookmarksByStory[story] ?? []).filter((b) => b.seq !== seq);
				return null;
			}
			case "cancel":
				return true;
			case "preview_prompt":
				return previewJson;
			case "get_presence": {
				const story = String(args?.story ?? "");
				return [...(presenceByStory[story] ?? stories.find((s) => s.id === story)?.people ?? [])];
			}
			case "set_presence": {
				const story = String(args?.story ?? "");
				const next = Array.isArray(args?.people) ? (args.people as string[]) : [];
				presenceByStory[story] = [...next];
				return null;
			}
			case "get_room_cast": {
				const conversationId = String(args?.conversationId ?? "");
				return {
					enabled: true,
					members: [
						{
							id: "cast-hana",
							characterId: "char-yuna",
							conversationId: null,
							name: "하나",
							description: "서점 알바생",
							avatar: null,
							avatarFit: null,
							color: null,
							status: "",
							alwaysActive: false,
							keys: [],
							aliases: [],
							enabled: true,
							sortOrder: 0,
							updatedAt: 0,
							offHere: roomCastOff.has(`${conversationId}:cast-hana`),
						},
					],
				};
			}
			case "set_room_cast_off": {
				const key = `${String(args?.conversationId ?? "")}:${String(args?.castMemberId ?? "")}`;
				if (args?.off) roomCastOff.add(key);
				else roomCastOff.delete(key);
				return null;
			}
			case "get_story_clock": {
				const story = String(args?.story ?? "");
				return (
					clockByStory.get(story) ?? {
						at: "2026-12-13T09:00:00Z",
						driver: "realtime",
						paused: false,
						gap: null,
					}
				);
			}
			case "resolve_story_clock_gap": {
				const story = String(args?.story ?? "");
				const cur = clockByStory.get(story) ?? {
					at: "2026-12-13T09:00:00Z",
					driver: "realtime",
					paused: false,
					gap: null,
				};
				const next = { ...cur, gap: null };
				clockByStory.set(story, next);
				return next;
			}
			case "list_held_drafts": {
				const story = String(args?.story ?? "");
				return (heldDraftsByStory.get(story) ?? []).map((d) => ({ ...d }));
			}
			case "commit_held_draft":
			case "discard_held_draft": {
				const taskId = String(args?.taskId ?? "");
				for (const [k, list] of heldDraftsByStory.entries()) {
					heldDraftsByStory.set(
						k,
						list.filter((d) => d.id !== taskId),
					);
				}
				return null;
			}
			case "get_broken_refs":
				return [];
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
			hidden: false,
			candidateCount: 1,
			chosenIndex: 0,
		});
		eventsByStory[story] = list;
		return seq;
	}

	function setEventCandidate(story: string, seq: string, body: string, candidateCount: number, chosenIndex: number) {
		const list = eventsByStory[story] ?? [];
		const target = list.find((e) => e.seq === seq);
		if (target) {
			target.body = body;
			target.candidateCount = candidateCount;
			target.chosenIndex = chosenIndex;
		}
	}

	return { controller, appendAssistantReply, setEventCandidate };
}

describe("ChatView (real IPC scene screen)", () => {
	let mock: MockInvokeController | null = null;

	beforeEach(() => {
		chatPanel.tab = "settings";
		toasts.items = [];
	});

	afterEach(() => {
		mock?.restore();
		mock = null;
		toasts.items = [];
	});

	it("registers chat tabs with optional memory and renders document metadata without a scene header", async () => {
		mock = setupSceneMock().controller;
		const store = createSceneStore(() => createIpcSceneBackend());
		const previous = theme.setting.chat;
		theme.setting.chat = { ...theme.chat, showModelName: true, showTokens: true };
		try {
			const view = render(ChatView, { props: { store, memoryEnabled: false } });
			const article = await screen.findByRole("article");
			expect(document.querySelector(".scene-head")).toBeNull();
			await within(article).findByText("gemini-test");
			const header = article.querySelector(".sc-msg-ai .sc-msg-head")!;
			expect(header).toHaveTextContent("#1");
			expect(header).toHaveTextContent("유나");
			expect(header).toHaveTextContent("gemini-test");
			expect(header).toHaveTextContent("888 tok");
			expect(header.querySelector("time")).toBeTruthy();
			expect(article.querySelector(".msg-card")).toBeNull();
			const ids = () => chatPanel.tabs.map((t) => t.id);
			expect(ids()).toEqual(["settings", "context", "toc", "branches", "assets", "cast"]);
			await view.rerender({ store, memoryEnabled: true });
			expect(ids()).toEqual(["settings", "context", "toc", "memory", "branches", "assets", "cast"]);
		} finally {
			theme.setting.chat = previous;
		}
	});

	it("saves conversation patches and restores memo and author note depth", async () => {
		mock = setupSceneMock().controller;
		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });
		const memo = await screen.findByLabelText(/메모 \(AI/);
		await fireEvent.input(memo, { target: { value: "내 메모" } });
		await fireEvent.blur(memo);
		const note = screen.getByLabelText("작가 노트");
		await fireEvent.input(note, { target: { value: "짧은 문장" } });
		await fireEvent.blur(note);
		const depth = screen.getByLabelText("작가 노트 깊이");
		await fireEvent.input(depth, { target: { value: "7" } });
		await fireEvent.blur(depth);
		const updates = () => mock!.calls.filter((c) => c.cmd === "update_story_settings").map((c) => c.args);
		await waitFor(() => expect(updates()).toEqual([
			{ story: "story-bookstore", patch: { memo: "내 메모" } },
			{ story: "story-bookstore", patch: { authorNote: "짧은 문장", authorNoteDepth: 4 } },
			{ story: "story-bookstore", patch: { authorNote: "짧은 문장", authorNoteDepth: 7 } },
		]));
		await fireEvent.click(screen.getByRole("tab", { name: "컨텍스트·프리셋" }));
		await waitFor(() => expect(mock!.calls.some((c) => c.cmd === "context_usage")).toBe(true));
		await fireEvent.click(screen.getByRole("tab", { name: "대화 설정" }));
		expect(screen.getByLabelText(/메모 \(AI/)).toHaveValue("내 메모");
		expect(screen.getByLabelText("작가 노트 깊이")).toHaveValue(7);
	});

	it("loads stories and scene events from IPC and switches stories on click", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const storyList = screen.getByRole("complementary", { name: "이야기 목록" });
		await waitFor(() =>
			expect(within(storyList).getByRole("button", { name: "비 오는 날의 서점" })).toBeInTheDocument(),
		);
		const log = screen.getByRole("article");
		await waitFor(() =>
			expect(within(log).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument(),
		);

		await fireEvent.click(within(storyList).getByRole("button", { name: "옥상 벤치의 오후" }));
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
		await waitFor(() => expect(within(log).getByText(savedReply)).toBeInTheDocument());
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

	it("creates a new story via the persona-only dialog calling create_story without character re-pick", async () => {
		const { controller } = setupSceneMock({
			people: [
				{ id: "persona-me", kind: "persona", name: "나", card: {}, meta: {} },
				{ id: "persona-alt", kind: "persona", name: "여행자", card: {}, meta: {} },
				{ id: "char-yuna", kind: "character", name: "유나", card: {}, meta: {} },
				{ id: "char-minji", kind: "character", name: "민지", card: {}, meta: {} },
			],
		});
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

		await waitFor(() => expect(within(dialog).getByLabelText(/페르소나/)).toBeInTheDocument());
		// No second character picker in the 1.0-aligned dialog
		expect(within(dialog).queryByRole("button", { name: "출연진에 추가" })).toBeNull();

		await fireEvent.change(within(dialog).getByLabelText(/페르소나/), { target: { value: "persona-alt" } });
		await fireEvent.input(within(dialog).getByLabelText(/제목/), { target: { value: "밤바다 산책" } });

		await fireEvent.click(within(dialog).getByRole("button", { name: "만들기" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "create_story")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "create_story")?.args).toEqual({
			title: "밤바다 산책",
			persona: "persona-alt",
			people: ["char-yuna"],
			preset: "preset-default",
			profile: "profile-main",
		});

		await waitFor(() => expect(screen.getByRole("button", { name: "밤바다 산책" })).toHaveAttribute("aria-current", "true"));
	});

	it("shows empty-state guidance in the persona-only new-story dialog when personas are missing", async () => {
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
		expect(within(dialog).getByRole("button", { name: "만들기" })).toBeDisabled();
	});

	it("opens prompt preview from the AI message, calls preview_prompt, renders role-labelled messages, and never calls send", async () => {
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
						candidateCount: 1,
						chosenIndex: 0,
					},
				];
			},
			async send() {},
			async regenerate() {},
			async swipeGenerate() {},
			async continueLast() {},
			async chooseCandidate() {},
			async editMessage() {},
			async deleteMessage() {},
			async setMessageHidden() {},
			async renameStory() {},
			async pinStory() {},
			async deleteStory() {},
			async forkAt() {
				return "fake-fork";
			},
			async listBranches(storyId) {
				return { id: storyId, forkSeq: null, preview: null, children: [] };
			},
			async addImage() {
				return { seq: 2, path: "/mock/fake.png", mime: "image/png" };
			},
			async imagePath() {
				return "/mock/fake.png";
			},
			async listBookmarks() {
				return [];
			},
			async addBookmark() {},
			async removeBookmark() {},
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

	it("shows swipe arrows on latest AI message only, calls choose_candidate, and never calls regenerate or send", async () => {
		const { controller } = setupSceneMock({
			eventsByStory: {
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
						body: "첫 번째 AI 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 2,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "사용자 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "3",
						at: "2026-12-13T09:02:00Z",
						realAt: "2026-12-13T09:02:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "두 번째 후보",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 3,
						chosenIndex: 1,
					},
				],
			},
			candidatesByEvent: {
				"story-bookstore:3": ["첫 번째 후보", "두 번째 후보", "세 번째 후보"],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("두 번째 후보")).toBeInTheDocument());

		const olderMsg = document.getElementById("msg-story-bookstore-1") as HTMLElement;
		const userMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		const latestMsg = document.getElementById("msg-story-bookstore-3") as HTMLElement;

		expect(within(olderMsg).queryByRole("button", { name: "이전 응답" })).toBeNull();
		expect(within(userMsg).queryByRole("button", { name: "이전 응답" })).toBeNull();
		expect(within(latestMsg).getByText("2 / 3")).toBeInTheDocument();

		await fireEvent.click(within(latestMsg).getByRole("button", { name: "이전 응답" }));
		await waitFor(() => expect(within(latestMsg).getByText("1 / 3")).toBeInTheDocument());
		expect(within(latestMsg).getByText("첫 번째 후보")).toBeInTheDocument();
		expect(within(latestMsg).getByRole("button", { name: "이전 응답" })).toBeDisabled();

		await fireEvent.click(within(latestMsg).getByRole("button", { name: "다음 응답" }));
		await waitFor(() => expect(within(latestMsg).getByText("2 / 3")).toBeInTheDocument());

		await fireEvent.click(within(latestMsg).getByRole("button", { name: "다음 응답" }));
		await waitFor(() => expect(within(latestMsg).getByText("3 / 3")).toBeInTheDocument());
		expect(within(latestMsg).getByText("세 번째 후보")).toBeInTheDocument();
		expect(within(latestMsg).getByRole("button", { name: "새 응답 만들기 (스와이프)" })).not.toBeDisabled();

		const chooseCalls = controller.calls.filter((c) => c.cmd === "choose_candidate");
		expect(chooseCalls.map((c) => c.args)).toEqual([
			{ story: "story-bookstore", seq: "3", index: 0 },
			{ story: "story-bookstore", seq: "3", index: 1 },
			{ story: "story-bookstore", seq: "3", index: 2 },
		]);
		expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);
	});

	it("regenerate sends one request even on double click, disables actions in flight, and streams in the same bubble", async () => {
		const { controller, setEventCandidate } = setupSceneMock({
			eventsByStory: {
				"story-bookstore": [
					{
						story: "story-bookstore",
						seq: "1",
						at: "2026-12-13T09:00:00Z",
						realAt: "2026-12-13T09:00:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "비 오는 날엔 뭐 읽어?",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "원래 응답",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("원래 응답")).toBeInTheDocument());
		const latestMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;

		await fireEvent.click(within(latestMsg).getByRole("button", { name: "더 보기" }));
		const regenItem = await waitFor(() => screen.getByRole("menuitem", { name: "다시 생성" }));
		await fireEvent.click(regenItem);
		await fireEvent.click(regenItem);

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(1));
		const firstCall = controller.calls.find((c) => c.cmd === "regenerate");
		expect(firstCall?.args?.story).toBe("story-bookstore");
		expect(firstCall?.args?.seq).toBe("2");
		const firstReqId = String(firstCall?.args?.requestId);
		expect(firstReqId.length).toBeGreaterThan(10);

		// While in flight, menu items for regenerate and continue are disabled
		await fireEvent.click(within(latestMsg).getByRole("button", { name: "더 보기" }));
		expect(screen.getByRole("menuitem", { name: "다시 생성" })).toBeDisabled();
		expect(screen.getByRole("menuitem", { name: "이어 쓰기" })).toBeDisabled();
		await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

		// Streaming renders in the same message bubble (no duplicate live bubble)
		expect(document.querySelectorAll(".sc-msg-live")).toHaveLength(1);
		expect(within(latestMsg).getByRole("status", { name: "응답 입력 중" })).toBeInTheDocument();

		controller.emitEvent("generate://delta", { requestId: firstReqId, delta: "새로 쓴 " });
		await tick();
		controller.emitEvent("generate://delta", { requestId: firstReqId, delta: "응답이야." });
		await tick();
		expect(within(latestMsg).getByText("새로 쓴 응답이야.")).toBeInTheDocument();
		expect(document.querySelectorAll(".sc-msg-live")).toHaveLength(1);

		// Regenerate replaces current reply and keeps swipe count (no new swipe candidate)
		setEventCandidate("story-bookstore", "2", "새로 쓴 응답이야. (확정)", 1, 0);
		controller.emitEvent("generate://done", { requestId: firstReqId, state: "completed", seq: "2" });

		await waitFor(() => expect(store.streaming).toBe(false));
		await waitFor(() => expect(within(latestMsg).getByText("새로 쓴 응답이야. (확정)")).toBeInTheDocument());
		expect(within(latestMsg).getByText("1 / 1")).toBeInTheDocument();
		expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(1);
		expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(0);
	});

	it("continue from message menu calls continue_last and appends deltas in the same bubble", async () => {
		const { controller, setEventCandidate } = setupSceneMock({
			eventsByStory: {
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
						body: "문장을 반쯤 쓰다가 ",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/문장을 반쯤 쓰다가/)).toBeInTheDocument());
		const latestMsg = document.getElementById("msg-story-bookstore-1") as HTMLElement;

		await fireEvent.click(within(latestMsg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(await waitFor(() => screen.getByRole("menuitem", { name: "이어 쓰기" })));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "continue_last")).toHaveLength(1));
		const reqId = String(controller.calls.find((c) => c.cmd === "continue_last")?.args?.requestId);

		controller.emitEvent("generate://delta", { requestId: reqId, delta: "끝까지 이어 적었다." });
		await tick();
		expect(within(latestMsg).getByText("문장을 반쯤 쓰다가 끝까지 이어 적었다.")).toBeInTheDocument();

		setEventCandidate("story-bookstore", "1", "문장을 반쯤 쓰다가 끝까지 이어 적었다.", 1, 0);
		controller.emitEvent("generate://done", { requestId: reqId, state: "completed", seq: "1" });
		await waitFor(() => expect(store.streaming).toBe(false));
	});

	it("does not offer regenerate or continue in the menu of older or user messages", async () => {
		const { controller } = setupSceneMock({
			eventsByStory: {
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
						body: "이전 AI 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "사용자 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "3",
						at: "2026-12-13T09:02:00Z",
						realAt: "2026-12-13T09:02:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "마지막 AI 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("마지막 AI 메시지")).toBeInTheDocument());

		const olderAi = document.getElementById("msg-story-bookstore-1") as HTMLElement;
		await fireEvent.click(within(olderAi).getByRole("button", { name: "더 보기" }));
		expect(screen.getByRole("menuitem", { name: "복사" })).toBeInTheDocument();
		expect(screen.getByRole("menuitem", { name: "여기서 분기" })).toBeInTheDocument();
		expect(screen.queryByRole("menuitem", { name: "다시 생성" })).toBeNull();
		expect(screen.queryByRole("menuitem", { name: "이어 쓰기" })).toBeNull();
		await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

		const userMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		await fireEvent.click(within(userMsg).getByRole("button", { name: "더 보기" }));
		expect(screen.getByRole("menuitem", { name: "복사" })).toBeInTheDocument();
		expect(screen.getByRole("menuitem", { name: "여기서 분기" })).toBeInTheDocument();
		expect(screen.queryByRole("menuitem", { name: "다시 생성" })).toBeNull();
		expect(screen.queryByRole("menuitem", { name: "이어 쓰기" })).toBeNull();
	});

	it("fork from message menu calls fork_at and switches to the new story", async () => {
		const { controller } = setupSceneMock({
			eventsByStory: {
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
						body: "첫 장면",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "분기 기준 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "3",
						at: "2026-12-13T09:02:00Z",
						realAt: "2026-12-13T09:02:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "분기 이후의 메시지",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("분기 이후의 메시지")).toBeInTheDocument());

		const targetMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		await fireEvent.click(within(targetMsg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "여기서 분기" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "fork_at")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "fork_at")?.args).toEqual({
			story: "story-bookstore",
			seq: "2",
		});

		await waitFor(() => expect(store.activeStoryId).toBe("story-fork-1"));
		await waitFor(() =>
			expect(
				controller.calls.some(
					(c) => (c.cmd === "load_story_page" || c.cmd === "list_scene") && c.args?.story === "story-fork-1",
				),
			).toBe(true),
		);
		await waitFor(() => expect(within(log).getByText("분기 기준 메시지")).toBeInTheDocument());
		expect(within(log).queryByText("분기 이후의 메시지")).toBeNull();
	});

	it("branch panel lists branches from list_branches and switches story when selected", async () => {
		const tree: Branch_Serialize = {
			id: "story-bookstore",
			forkSeq: null,
			preview: "서점 본줄기",
			children: [
				{
					id: "story-branch-alt",
					forkSeq: "1",
					preview: "우산 없이 빗속으로 뛰었다",
					children: [],
				},
			],
		};

		const { controller } = setupSceneMock({
			stories: [
				{
					id: "story-bookstore",
					title: "비 오는 날의 서점",
					pinned: false,
					persona: "persona-me",
					people: ["char-yuna"],
					preset: null,
					profile: "profile-main",
				},
				{
					id: "story-branch-alt",
					title: "빗속의 갈래",
					pinned: false,
					persona: "persona-me",
					people: ["char-yuna"],
					preset: null,
					profile: "profile-main",
				},
			],
			eventsByStory: {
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
						body: "처마 아래서 기다렸다.",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
				"story-branch-alt": [
					{
						story: "story-branch-alt",
						seq: "1",
						at: "2026-12-13T09:00:00Z",
						realAt: "2026-12-13T09:00:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "처마 아래서 기다렸다.",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-branch-alt",
						seq: "2",
						at: "2026-12-13T09:03:00Z",
						realAt: "2026-12-13T09:03:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "우산 없이 빗속으로 뛰었다.",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
			branchesByStory: {
				"story-bookstore": tree,
				"story-branch-alt": tree,
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("처마 아래서 기다렸다.")).toBeInTheDocument());

		await fireEvent.click(screen.getByRole("tab", { name: "분기" }));
		await waitFor(() =>
			expect(
				controller.calls.some((c) => c.cmd === "list_branches" && c.args?.story === "story-bookstore"),
			).toBe(true),
		);

		const panel = screen.getByRole("complementary", { name: "대화 패널" });
		await waitFor(() => expect(within(panel).getByRole("button", { name: /빗속의 갈래/ })).toBeInTheDocument());
		expect(within(panel).getByRole("button", { name: /비 오는 날의 서점/ })).toBeInTheDocument();

		await fireEvent.click(within(panel).getByRole("button", { name: /빗속의 갈래/ }));

		await waitFor(() => expect(store.activeStoryId).toBe("story-branch-alt"));
		await waitFor(() => expect(within(log).getByText("우산 없이 빗속으로 뛰었다.")).toBeInTheDocument());
	});

	it("uploads an illustration via the 1.0 plus menu calling add_image with bytes and renders it with not-sent note", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() =>
			expect(within(log).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument(),
		);

		// 1.0 input bar: + menu exposes illustration insertion (no general file attachments)
		await fireEvent.click(screen.getByRole("button", { name: "추가 기능" }));
		expect(await screen.findByRole("menuitem", { name: "삽화 넣기" })).toBeInTheDocument();
		await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

		const fileInput = document.querySelector('input[type="file"]') as HTMLInputElement;
		expect(fileInput).not.toBeNull();
		expect(fileInput.accept).toBe("image/png,image/jpeg,image/webp,image/gif");

		const rawBytes = [137, 80, 78, 71, 13, 10, 26, 10];
		const file = new File([new Uint8Array(rawBytes)], "rain.png", { type: "image/png" });
		await fireEvent.change(fileInput, { target: { files: [file] } });

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "add_image")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "add_image")?.args).toEqual({
			story: "story-bookstore",
			afterSeq: "1",
			fileName: "rain.png",
			bytes: rawBytes,
		});
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);

		const img = await waitFor(() => within(log).getByRole("img", { name: "삽화" }));
		expect(img.getAttribute("src")).toContain("asset://localhost/");
		expect(img.getAttribute("src")).toContain(encodeURIComponent("/mock/images/story-bookstore/2-rain.png"));
		expect(within(log).getByText("삽화 · AI에게 보내지 않음")).toBeInTheDocument();
	});

	it("renders an existing image event as a legacy illustration block using image_path and convertFileSrc", async () => {
		const { controller } = setupSceneMock({
			eventsByStory: {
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
						body: "비 오는 서점 풍경",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:02:00Z",
						realAt: "2026-12-13T09:02:00Z",
						channel: "scene",
						kind: "image",
						actor: "persona-me",
						place: null,
						body: "",
						meta: { path: "images/story-bookstore/scene.webp", mime: "image/webp" },
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
			imagePathsByEvent: {
				"story-bookstore:2": "C:\\data\\images\\story-bookstore\\scene.webp",
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		const img = await waitFor(() => within(log).getByRole("img", { name: "삽화" }));
		expect(
			controller.calls.some((c) => c.cmd === "image_path" && c.args?.story === "story-bookstore" && c.args?.seq === "2"),
		).toBe(true);
		expect(img.getAttribute("src")).toBe(
			`asset://localhost/${encodeURIComponent("C:\\data\\images\\story-bookstore\\scene.webp")}`,
		);
		expect(img.closest("figure.sc-illust")).not.toBeNull();
		expect(within(log).getByText("삽화 · AI에게 보내지 않음")).toBeInTheDocument();
	});

	it("bookmark toggle in message menu calls add_bookmark and remove_bookmark", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() =>
			expect(within(log).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument(),
		);
		const msg = document.getElementById("msg-story-bookstore-1") as HTMLElement;

		await fireEvent.click(within(msg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "북마크" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "add_bookmark")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "add_bookmark")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
			note: null,
		});
		await waitFor(() => expect(within(msg).getByTitle("북마크됨")).toBeInTheDocument());

		await fireEvent.click(within(msg).getByRole("button", { name: "더 보기" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "북마크 해제" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "remove_bookmark")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "remove_bookmark")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
		});
		await waitFor(() => expect(within(msg).queryByTitle("북마크됨")).toBeNull());
	});

	it("bookmark list panel jumps to the bookmarked message, edits note, and removes bookmark", async () => {
		const { controller } = setupSceneMock({
			eventsByStory: {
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
						body: "첫 번째 서점 장면",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "두 번째 대사",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
				],
			},
			bookmarksByStory: {
				"story-bookstore": [{ story: "story-bookstore", seq: "1", note: "비 오는 첫 만남" }],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("두 번째 대사")).toBeInTheDocument());

		await fireEvent.click(screen.getByRole("tab", { name: "목차" }));
		const panel = screen.getByRole("complementary", { name: "대화 패널" });
		await fireEvent.click(within(panel).getByRole("button", { name: "북마크" }));
		const jumpBtn = await waitFor(() => within(panel).getByRole("button", { name: /비 오는 첫 만남/ }));

		const targetMsg = document.getElementById("msg-story-bookstore-1") as HTMLElement;
		const scrollSpy = vi.fn();
		targetMsg.scrollIntoView = scrollSpy;

		await fireEvent.click(jumpBtn);
		await waitFor(() => expect(scrollSpy).toHaveBeenCalledTimes(1));
		expect(targetMsg.classList.contains("jumped")).toBe(true);

		await fireEvent.click(within(panel).getByRole("button", { name: "메모 편집" }));
		const noteInput = within(panel).getByLabelText("북마크 메모");
		await fireEvent.input(noteInput, { target: { value: "우산을 접던 순간" } });
		await fireEvent.click(within(panel).getByRole("button", { name: "저장" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "add_bookmark")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "add_bookmark")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
			note: "우산을 접던 순간",
		});
		await waitFor(() => expect(within(panel).getByRole("button", { name: /우산을 접던 순간/ })).toBeInTheDocument());

		await fireEvent.click(within(panel).getByRole("button", { name: "북마크 지우기" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "remove_bookmark")).toHaveLength(1));
		await waitFor(() => expect(within(panel).getByText(/메시지 메뉴에서 '북마크'를 누르면/)).toBeInTheDocument());
	});

	it("renders scene presence chips via ChipPicker and calls get_presence and set_presence", async () => {
		const { controller } = setupSceneMock({
			stories: [
				{
					id: "story-bookstore",
					title: "비 오는 날의 서점",
					pinned: false,
					persona: "persona-me",
					people: ["char-yuna", "char-minji"],
					preset: null,
					profile: "profile-main",
				},
			],
			presenceByStory: {
				"story-bookstore": ["char-yuna"],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await fireEvent.click(await screen.findByRole("tab", { name: "출연진" }));
		const presenceGroup = await waitFor(() => screen.getByRole("group", { name: "장면 참여 인물" }));
		await waitFor(() => expect(within(presenceGroup).getByText("유나")).toBeInTheDocument());
		expect(controller.calls.some((c) => c.cmd === "get_presence" && c.args?.story === "story-bookstore")).toBe(true);

		// Add 민지 to scene presence
		await fireEvent.click(within(presenceGroup).getByRole("button", { name: "장면 참여 인물에 추가" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "민지" }));

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "set_presence")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "set_presence")?.args).toEqual({
			story: "story-bookstore",
			people: ["char-yuna", "char-minji"],
		});
		expect(within(presenceGroup).getByText("민지")).toBeInTheDocument();

		// Remove 유나 from scene presence
		await fireEvent.click(within(presenceGroup).getByRole("button", { name: "유나 제거" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "set_presence")).toHaveLength(2));
		expect(controller.calls.filter((c) => c.cmd === "set_presence")[1]?.args).toEqual({
			story: "story-bookstore",
			people: ["char-minji"],
		});
	});

	it("toggles into ReadView hiding the composer and returns to chat mode", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		render(Titlebar, { props: { scene: store, showWindowControls: false } });
		await fireEvent.click(screen.getByRole("button", { name: "대화 동작" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "읽기 모드" }));

		await waitFor(() => expect(screen.queryByLabelText("메시지 입력")).toBeNull());
		expect(within(screen.getByRole("article")).getByText(/서점 문 앞 처마 아래서 우산을 접으며 유나가 고개를 돌렸다/)).toBeInTheDocument();

		await fireEvent.click(screen.getByRole("button", { name: "대화 동작" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "채팅 모드" }));
		await waitFor(() => expect(screen.getByLabelText("메시지 입력")).toBeInTheDocument());
	});

	it("opens the Cast side panel calling get_room_cast and toggles member presence via set_room_cast_off", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("article")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("tab", { name: "출연진" }));

		const panel = await waitFor(() => screen.getByRole("complementary", { name: "대화 패널" }));
		const toggle = await waitFor(() =>
			within(panel).getByRole("switch", { name: "하나을(를) 이 대화방에 포함" }),
		);
		expect(controller.calls.some((c) => c.cmd === "get_room_cast")).toBe(true);
		await fireEvent.click(toggle);

		await waitFor(() =>
			expect(
				controller.calls.some(
					(c) => c.cmd === "set_room_cast_off" && c.args?.castMemberId === "cast-hana" && c.args?.off === true,
				),
			).toBe(true),
		);
	});

	it("message edit, hide-from-AI, and delete invoke IPC commands and update the scene", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });
		render(ConfirmHost);

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText(/서점 문 앞 처마 아래서/)).toBeInTheDocument());
		const msg = document.getElementById("msg-story-bookstore-1") as HTMLElement;

		// Edit message
		await fireEvent.click(within(msg).getByRole("button", { name: "수정" }));
		const editor = within(msg).getByLabelText("메시지 수정") as HTMLTextAreaElement;
		await fireEvent.input(editor, { target: { value: "고친 문장입니다." } });
		await fireEvent.click(within(msg).getByRole("button", { name: "저장" }));

		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "edit_message")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "edit_message")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
			content: "고친 문장입니다.",
		});
		await waitFor(() => expect(within(msg).getByText("고친 문장입니다.")).toBeInTheDocument());

		// Hide from AI
		await fireEvent.click(within(msg).getByRole("button", { name: "AI에게 숨기기" }));
		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "set_message_hidden")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "set_message_hidden")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
			hidden: true,
		});
		await waitFor(() => expect(within(msg).getByText("AI에게 숨김")).toBeInTheDocument());

		// Delete message with confirmation
		await fireEvent.click(within(msg).getByRole("button", { name: "삭제" }));
		const dialog = await waitFor(() => document.querySelector("dialog[open]") as HTMLElement);
		await fireEvent.click(within(dialog).getByRole("button", { name: "삭제" }));

		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "delete_message")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "delete_message")?.args).toEqual({
			story: "story-bookstore",
			seq: "1",
		});
		await waitFor(() => expect(document.getElementById("msg-story-bookstore-1")).toBeNull());
	});

	it("story menus in sidebar rename, pin, and delete stories via IPC commands", async () => {
		const { controller } = setupSceneMock();
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });
		render(ConfirmHost);

		const sidebar = await waitFor(() => screen.getByRole("complementary", { name: "이야기 목록" }));
		await waitFor(() => expect(within(sidebar).getByRole("button", { name: "옥상 벤치의 오후" })).toBeInTheDocument());

		async function choose(title: string, action: string) {
			await fireEvent.click(await within(sidebar).findByRole("button", { name: title + " 메뉴" }));
			await fireEvent.click(await screen.findByRole("menuitem", { name: action }));
		}
		await choose("옥상 벤치의 오후", "이름 바꾸기");
		const rename = await screen.findByRole("dialog");
		await fireEvent.input(within(rename).getByRole("textbox"), { target: { value: "저녁 노을의 옥상" } });
		await fireEvent.click(within(rename).getByRole("button", { name: "저장" }));

		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "rename_story")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "rename_story")?.args).toEqual({
			story: "story-rooftop",
			title: "저녁 노을의 옥상",
		});

		// Pin story
		await choose("저녁 노을의 옥상", "고정");
		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "pin_story")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "pin_story")?.args).toEqual({
			story: "story-rooftop",
			pinned: true,
		});
		await waitFor(() =>
			expect(
				within(sidebar.querySelectorAll(".row")[0] as HTMLElement).getByRole("button", { name: "저녁 노을의 옥상" }),
			).toBeInTheDocument(),
		);

		// Delete story with confirmation
		await choose("저녁 노을의 옥상", "삭제");
		const dialog = await waitFor(() => document.querySelector("dialog[open]") as HTMLElement);
		await fireEvent.click(within(dialog).getByRole("button", { name: "삭제" }));

		await waitFor(() => expect(controller.calls.some((c) => c.cmd === "delete_story")).toBe(true));
		expect(controller.calls.find((c) => c.cmd === "delete_story")?.args).toEqual({
			story: "story-rooftop",
		});
	});

	it("swiping right past the last candidate calls swipe_generate once and disables while in flight", async () => {
		const { controller, setEventCandidate } = setupSceneMock({
			eventsByStory: {
				"story-bookstore": [
					{
						story: "story-bookstore",
						seq: "1",
						at: "2026-12-13T09:00:00Z",
						realAt: "2026-12-13T09:00:00Z",
						channel: "scene",
						kind: "message",
						actor: "persona-me",
						place: null,
						body: "안녕!",
						meta: {},
						deleted: false,
						hidden: false,
						candidateCount: 1,
						chosenIndex: 0,
					},
					{
						story: "story-bookstore",
						seq: "2",
						at: "2026-12-13T09:01:00Z",
						realAt: "2026-12-13T09:01:00Z",
						channel: "scene",
						kind: "message",
						actor: "char-yuna",
						place: null,
						body: "두 번째 후보",
						meta: { candidates: ["첫 번째 후보", "두 번째 후보"], chosen: 1 },
						deleted: false,
						hidden: false,
						candidateCount: 2,
						chosenIndex: 1,
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("두 번째 후보")).toBeInTheDocument());
		const latestMsg = document.getElementById("msg-story-bookstore-2") as HTMLElement;
		expect(within(latestMsg).getByText("2 / 2")).toBeInTheDocument();

		const swipeRightBtn = within(latestMsg).getByRole("button", { name: "새 응답 만들기 (스와이프)" });
		await fireEvent.click(swipeRightBtn);
		await fireEvent.click(swipeRightBtn);

		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(1));
		expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "choose_candidate")).toHaveLength(0);
		const swipeCall = controller.calls.find((c) => c.cmd === "swipe_generate");
		expect(swipeCall?.args?.story).toBe("story-bookstore");
		expect(swipeCall?.args?.seq).toBe("2");
		const reqId = String(swipeCall?.args?.requestId);

		// Swipe controls are hidden/disabled while in flight (live state)
		expect(within(latestMsg).queryByRole("button", { name: "새 응답 만들기 (스와이프)" })).toBeNull();

		controller.emitEvent("generate://delta", { requestId: reqId, delta: "세 번째 후보" });
		await tick();
		expect(within(latestMsg).getByText("세 번째 후보")).toBeInTheDocument();

		setEventCandidate("story-bookstore", "2", "세 번째 후보 (확정)", 3, 2);
		controller.emitEvent("generate://done", { requestId: reqId, state: "completed", seq: "2" });

		await waitFor(() => expect(store.streaming).toBe(false));
		await waitFor(() => expect(within(latestMsg).getByText("세 번째 후보 (확정)")).toBeInTheDocument());
		expect(within(latestMsg).getByText("3 / 3")).toBeInTheDocument();
		expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(1);
	});

	it("new story shows greeting immediately with 0 send calls and alternate greetings as swipes", async () => {
		const { controller } = setupSceneMock({
			stories: [],
			eventsByStory: {},
			greetingsByChar: {
				"char-yuna": ["어서 와, 비 많이 오지?", "우산 거기 기대어 두면 돼."],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		await waitFor(() => expect(screen.getByRole("button", { name: "새 이야기 만들기" })).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "새 이야기 만들기" }));

		const dialog = await waitFor(() => document.querySelector("dialog[open]") as HTMLElement);
		const titleInput = (await within(dialog).findByLabelText("제목")) as HTMLInputElement;
		await fireEvent.input(titleInput, { target: { value: "첫 만남" } });
		await fireEvent.click(within(dialog).getByRole("button", { name: "만들기" }));

		// Greeting appears immediately with 0 send calls
		const log = await waitFor(() => screen.getByRole("article"));
		await waitFor(() => expect(within(log).getByText("어서 와, 비 많이 오지?")).toBeInTheDocument());
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(0);

		const greetingMsg = document.getElementById("msg-story-1-1") as HTMLElement;
		expect(within(greetingMsg).getByText("1 / 2")).toBeInTheDocument();

		// Swiping right chooses the alternate greeting with 0 generate calls
		await fireEvent.click(within(greetingMsg).getByRole("button", { name: "다음 응답" }));
		await waitFor(() => expect(within(greetingMsg).getByText("우산 거기 기대어 두면 돼.")).toBeInTheDocument());
		expect(within(greetingMsg).getByText("2 / 2")).toBeInTheDocument();
		expect(controller.calls.filter((c) => c.cmd === "choose_candidate")).toHaveLength(1);
		expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "swipe_generate")).toHaveLength(0);
		expect(controller.calls.filter((c) => c.cmd === "regenerate")).toHaveLength(0);
	});

	it("G2: shows inactivity clock gap banner only on the affected story and dismisses once resolved", async () => {
		const { controller } = setupSceneMock({
			clockByStory: {
				"story-bookstore": {
					at: "2026-12-13T09:00:00Z",
					driver: "realtime",
					paused: false,
					gap: null,
				},
				"story-rooftop": {
					at: "2026-12-15T09:00:00Z",
					driver: "realtime",
					paused: false,
					gap: { awayHours: 48, cappedHours: 24, resumeAt: "2026-12-13T09:00:00Z" },
				},
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		// Initial story (story-bookstore) has NO gap banner
		await waitFor(() => expect(screen.getByText(/서점 문 앞 처마 아래서/)).toBeInTheDocument());
		expect(screen.queryByText(/시간이 지났어요/)).toBeNull();

		// Switch to story-rooftop -> gap banner appears once for that story only
		const storyList = screen.getByRole("complementary", { name: "이야기 목록" });
		await fireEvent.click(within(storyList).getByRole("button", { name: "옥상 벤치의 오후" }));
		await waitFor(() => expect(screen.getByText(/48시간이 지났어요/)).toBeInTheDocument());

		// Click "직전 시각에서 이어가기" -> calls resolve_story_clock_gap(false) and hides banner
		await fireEvent.click(screen.getByRole("button", { name: "직전 시각에서 이어가기" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "resolve_story_clock_gap")).toHaveLength(1));
		expect(controller.calls.find((c) => c.cmd === "resolve_story_clock_gap")?.args).toEqual({
			story: "story-rooftop",
			keepElapsed: false,
		});
		await waitFor(() => expect(screen.queryByText(/48시간이 지났어요/)).toBeNull());
	});

	it("G3: surfaces held draft ('이전 맥락 초안') with commit/discard and unknown ('결과 확인 안 됨') state with manual dismiss", async () => {
		const { controller } = setupSceneMock({
			heldDraftsByStory: {
				"story-bookstore": [
					{
						id: "held-1",
						story: "story-bookstore",
						draft: "보류된 유나의 응답 초안",
						heldReason: "speaker_changed",
					},
				],
			},
		});
		mock = controller;

		const store = createSceneStore(() => createIpcSceneBackend());
		render(ChatView, { props: { store } });

		// Held draft ("이전 맥락 초안") is visible with manual commit/discard buttons
		await waitFor(() => expect(screen.getByText(/이전 맥락 초안/)).toBeInTheDocument());
		expect(screen.getByRole("button", { name: "그래도 넣기" })).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("button", { name: "버리기" }));
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "discard_held_draft")).toHaveLength(1));
		await waitFor(() => expect(screen.queryByText(/이전 맥락 초안/)).toBeNull());

		// Unknown ("결과 확인 안 됨") state is surfaced with dismiss control
		const input = screen.getByLabelText("메시지 입력") as HTMLTextAreaElement;
		await fireEvent.input(input, { target: { value: "네트워크 끊김 테스트" } });
		await fireEvent.keyDown(input, { key: "Enter" });
		await waitFor(() => expect(controller.calls.filter((c) => c.cmd === "send")).toHaveLength(1));
		const reqId = String(controller.calls.find((c) => c.cmd === "send")?.args?.requestId);

		controller.emitEvent("generate://done", { requestId: reqId, state: "unknown", seq: null });
		await waitFor(() => expect(screen.getByText("· 결과 확인 안 됨")).toBeInTheDocument());
		await fireEvent.click(screen.getByRole("button", { name: "초안 닫기" }));
		await waitFor(() => expect(screen.queryByText("· 결과 확인 안 됨")).toBeNull());
	});
});
