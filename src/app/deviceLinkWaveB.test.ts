import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { RemoteStoryEvent, TaskTransport } from "$/lib/ipc/transport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";
import { createApp } from "./state.svelte";

type Mock = ReturnType<typeof createMockTransport>;

/** A mock engine that also lets the test send what the host says changed. */
function withStoryEvents(base: Mock, remote = false) {
	const listeners = new Set<(event: { payload: RemoteStoryEvent }) => void>();
	const transport: TaskTransport = {
		...base,
		...(remote
			? {
					remote: true,
					remoteInfo: { mode: "app", hostId: "host-1", hostName: "PC", hostDeviceId: "dev-host", storyDatabaseId: "db-1", role: "manage", peerKind: "app", restoreGeneration: "1", visibilityEpoch: "1", viewPort: 37913 },
				}
			: {}),
		events: {
			...base.events,
			storyEvent: {
				listen: async cb => {
					listeners.add(cb);
					return () => void listeners.delete(cb);
				},
			},
		},
	};
	const send = (payload: RemoteStoryEvent) => {
		for (const cb of listeners) cb({ payload });
	};
	return { transport, send };
}

beforeEach(() => {
	localStorage.clear();
	setNarrow(false);
});
afterEach(() => {
	cleanup();
	toasts.length = 0;
	vi.restoreAllMocks();
});

describe("호스트 화면이 원격 변경을 바로 반영한다 (P1-5)", () => {
	it("다른 기기가 호스트에 쓴 변경이 오면 이야기와 출연진을 다시 읽는다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		await app.load();
		const stories = vi.spyOn(base.commands, "storyListV1");
		const casts = vi.spyOn(base.commands, "storyCastsV1");
		const before = app.changes;
		send({ kind: "storyChanged", visibilityEpoch: "1", restoreGeneration: "1" });
		await waitFor(() => expect(stories).toHaveBeenCalled());
		expect(casts).toHaveBeenCalled();
		expect(app.changes).toBeGreaterThan(before);
		app.destroy();
	});
});

describe("늦게 온 답은 새 답을 덮지 않는다 (P1-6)", () => {
	it("두 번 읽는 사이 먼저 물은 답이 나중에 오면 버린다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		await app.load();
		const real = await base.commands.storyListV1(false);
		const stale: Story[] = real.map(s => ({ ...s, title: `옛 ${s.title}` }));
		let late!: (list: Story[]) => void;
		vi.spyOn(base.commands, "storyListV1")
			.mockImplementationOnce(() => new Promise(done => (late = done)))
			.mockResolvedValueOnce(real);
		send({ kind: "storyChanged", visibilityEpoch: "1", restoreGeneration: "1" });
		send({ kind: "storyChanged", visibilityEpoch: "1", restoreGeneration: "1" });
		await waitFor(() => expect(late).toBeTypeOf("function"));
		await waitFor(() => expect(app.everyStory.map(s => s.title)).toEqual(real.map(s => s.title)));
		late(stale);
		await Promise.resolve();
		await new Promise(done => setTimeout(done, 0));
		expect(app.everyStory.some(s => s.title.startsWith("옛 "))).toBe(false);
		app.destroy();
	});

	it("복원 세대와 가시성 에포크는 늦은 이벤트로 뒤로 가지 않는다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		await app.load();
		send({ kind: "restoreChanged", visibilityEpoch: "7", restoreGeneration: "5" });
		expect(app.restoreGeneration).toBe("5");
		expect(app.visibilityEpoch).toBe("7");
		const turned = app.personaEpoch;
		send({ kind: "restoreChanged", visibilityEpoch: "3", restoreGeneration: "2" });
		expect(app.restoreGeneration).toBe("5");
		expect(app.visibilityEpoch).toBe("7");
		expect(app.personaEpoch).toBe(turned);
		app.destroy();
	});
});

describe("원격 설정 변경은 호스트가 허락한 칸만 보낸다 (P1-7)", () => {
	it("허락된 칸만 그대로 보내고 clearDefaultProfile 같은 칸을 덧붙이지 않는다", async () => {
		const base = createMockTransport();
		const { transport } = withStoryEvents(base, true);
		const app = createApp(transport);
		await app.load();
		const set = vi.spyOn(base.commands, "appSettingsSetV1");
		await app.change({ chapterRecent: 7, storyCards: false });
		expect(set).toHaveBeenCalledTimes(1);
		expect(set.mock.calls[0][0]).toEqual({ chapterRecent: 7, storyCards: false });
		app.destroy();
	});

	it("호스트만 바꾸는 칸은 보내지 않고 되돌린 뒤 알린다", async () => {
		const base = createMockTransport();
		const { transport } = withStoryEvents(base, true);
		const app = createApp(transport);
		await app.load();
		const before = app.settings?.defaultProfileId ?? null;
		const set = vi.spyOn(base.commands, "appSettingsSetV1");
		await app.change({ defaultProfileId: "someone-else" });
		expect(set).not.toHaveBeenCalled();
		expect(app.settings?.defaultProfileId ?? null).toBe(before);
		expect(toasts.length).toBeGreaterThan(0);
		app.destroy();
	});

	it("원격 날짜 형식은 호스트를 바꾸지 않고 다시 열 때도 유지된다", async () => {
		const base = createMockTransport();
		const { transport } = withStoryEvents(base, true);
		const app = createApp(transport);
		await app.load();
		const set = vi.spyOn(base.commands, "appSettingsSetV1");
		await app.change({ dateFormat: "yyyy-MM-dd" });
		expect(set).not.toHaveBeenCalled();
		app.destroy();
		const reopened = createApp(transport);
		await reopened.load();
		expect(reopened.settings?.dateFormat).toBe("yyyy-MM-dd");
		await reopened.change({ dateFormat: "" });
		reopened.destroy();
	});

	it("화면에만 쓰는 칸은 원격 호스트로 보내지 않는다", async () => {
		const base = createMockTransport();
		const { transport } = withStoryEvents(base, true);
		const app = createApp(transport);
		await app.load();
		const set = vi.spyOn(base.commands, "appSettingsSetV1");
		await app.change({ colorMode: "dark" });
		expect(set).not.toHaveBeenCalled();
		app.destroy();
	});
});

describe("원격에서 가시성 검증값을 함께 보낸다 (P1-8)", () => {
	async function openRemote() {
		history.replaceState(null, "", "#/story/story-root");
		const base = createMockTransport();
		await base.commands.storyAddCastMemberV1("story-root", "person-yuna");
		const { transport } = withStoryEvents(base, true);
		return { base, transport };
	}

	it("프롬프트 미리보기는 검증값을 보내고, 호스트 전용 캐시 진단은 부르지 않는다", async () => {
		const { base, transport } = await openRemote();
		const preview = vi.spyOn(base.commands, "generatePreviewPromptV1");
		const diagnostics = vi.spyOn(base.commands, "generateListCacheDiagnosticsV1");
		render(App, { transport });
		const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
		await waitFor(() => expect(preview).toHaveBeenCalled());
		expect(preview.mock.calls.at(-1)![0]).toMatchObject({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" });
		expect(diagnostics).not.toHaveBeenCalled();
	});

	it("기억 정리는 검증값을 보낸다", async () => {
		const { base, transport } = await openRemote();
		const start = vi.spyOn(base.commands, "memoryExtractStartV1");
		render(App, { transport });
		const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(await side.findByRole("tab", { name: "기억" }));
		await fireEvent.click(await side.findByRole("button", { name: "요약" }));
		await fireEvent.click(within(await screen.findByRole("dialog", { name: "기억 정리" })).getByRole("button", { name: "기억 정리" }));
		await waitFor(() => expect(start).toHaveBeenCalledWith(expect.objectContaining({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" })));
	});

	it("로컬 호스트에서는 캐시 진단을 그대로 읽는다", async () => {
		history.replaceState(null, "", "#/story/story-root");
		const base = createMockTransport();
		await base.commands.storyAddCastMemberV1("story-root", "person-yuna");
		const diagnostics = vi.spyOn(base.commands, "generateListCacheDiagnosticsV1");
		render(App, { transport: base });
		const side = within(await screen.findByRole("complementary", { name: "이야기 정보" }));
		await fireEvent.click(side.getByRole("tab", { name: "컨텍스트" }));
		await waitFor(() => expect(diagnostics).toHaveBeenCalled());
	});
});

describe("늦게 온 응답이 새 이야기·인물을 덮지 않는다 (P1-6)", () => {
	function later<T>() {
		let resolve: (value: T) => void = () => {};
		const promise = new Promise<T>(r => (resolve = r));
		return { promise, resolve };
	}

	it("이야기를 다시 읽은 두 응답이 거꾸로 와도 나중에 물은 것이 남는다", async () => {
		const base = createMockTransport();
		const app = createApp(base);
		await app.load();
		const id = app.stories[0].id;
		const page = await base.commands.storyTimelinePageV1({ storyId: id, limit: 1 });
		const slow = later<typeof page>();
		vi.spyOn(base.commands, "storyTimelinePageV1")
			.mockImplementationOnce(() => slow.promise)
			.mockResolvedValueOnce({ ...page, story: { ...page.story, title: "새 제목" } });
		const first = app.reread(id);
		await app.reread(id);
		expect(app.stories.find(s => s.id === id)?.title).toBe("새 제목");
		slow.resolve({ ...page, story: { ...page.story, title: "옛 제목" } });
		await first;
		expect(app.stories.find(s => s.id === id)?.title).toBe("새 제목");
	});

	it("인물 목록을 두 번 읽어 먼저 물은 답이 늦게 와도 버린다", async () => {
		const base = createMockTransport();
		const app = createApp(base);
		await app.load();
		const people = await base.commands.storyListPeopleV1(false);
		const slow = later<typeof people>();
		vi.spyOn(base.commands, "storyListPeopleV1")
			.mockImplementationOnce(() => slow.promise)
			.mockResolvedValueOnce(people.map(p => ({ ...p, name: `${p.name} 새` })));
		const first = app.changeHost(async () => {});
		await app.changeHost(async () => {});
		slow.resolve(people.map(p => ({ ...p, name: `${p.name} 옛` })));
		await first;
		expect(app.people.every(p => p.name.endsWith(" 새"))).toBe(true);
	});

	it("복원 전에 물은 인물 목록이 복원 뒤에 와도 버린다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base, true);
		const app = createApp(transport);
		await app.load();
		const people = await base.commands.storyListPeopleV1(false);
		expect(people.length).toBeGreaterThan(0);
		const slow = later<typeof people>();
		vi.spyOn(base.commands, "storyListPeopleV1")
			.mockImplementationOnce(() => slow.promise)
			.mockResolvedValueOnce(people.map(p => ({ ...p, name: `${p.name} 복원` })));
		const first = app.changeHost(async () => {});
		send({ kind: "restoreChanged", visibilityEpoch: "2", restoreGeneration: "2" });
		await waitFor(() => expect(app.people.every(p => p.name.endsWith(" 복원"))).toBe(true));
		slow.resolve(people.map(p => ({ ...p, name: `${p.name} 옛` })));
		await first;
		expect(app.people.every(p => p.name.endsWith(" 복원"))).toBe(true);
		app.destroy();
	});

	it("처음 복원 세대를 알게 되기 전에 load가 물은 인물 목록은 버리고 다시 읽는다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		expect(app.restoreGeneration).toBeNull();
		const people = await base.commands.storyListPeopleV1(false);
		const slow = later<typeof people>();
		const asked = vi.spyOn(base.commands, "storyListPeopleV1");
		asked
			.mockImplementationOnce(() => slow.promise)
			.mockResolvedValue(people.map(p => ({ ...p, name: `${p.name} 복원` })));
		const loading = app.load();
		await waitFor(() => expect(asked).toHaveBeenCalledTimes(1));
		send({ kind: "restoreChanged", visibilityEpoch: "2", restoreGeneration: "2" });
		expect(app.restoreGeneration).toBe("2");
		slow.resolve(people.map(p => ({ ...p, name: `${p.name} 옛` })));
		await loading;
		await waitFor(() => expect(app.people.length).toBeGreaterThan(0));
		await waitFor(() => expect(app.people.every(p => p.name.endsWith(" 복원"))).toBe(true));
		app.destroy();
	});

	it("처음 복원 세대를 알게 되기 전에 changeHost가 물은 인물 목록은 버리고 다시 읽는다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		const people = await base.commands.storyListPeopleV1(false);
		const slow = later<typeof people>();
		const asked = vi.spyOn(base.commands, "storyListPeopleV1");
		asked
			.mockImplementationOnce(() => slow.promise)
			.mockResolvedValue(people.map(p => ({ ...p, name: `${p.name} 복원` })));
		expect(app.restoreGeneration).toBeNull();
		const changing = app.changeHost(async () => {});
		await waitFor(() => expect(asked).toHaveBeenCalledTimes(1));
		send({ kind: "restoreChanged", visibilityEpoch: "2", restoreGeneration: "2" });
		expect(app.restoreGeneration).toBe("2");
		slow.resolve(people.map(p => ({ ...p, name: `${p.name} 옛` })));
		await changing;
		await waitFor(() => expect(app.people.length).toBeGreaterThan(0));
		await waitFor(() => expect(app.people.every(p => p.name.endsWith(" 복원"))).toBe(true));
		app.destroy();
	});

	it("load가 복원 세대 없이 끝난 뒤 처음 온 복원 알림에도 인물 목록을 다시 읽는다", async () => {
		const base = createMockTransport();
		const { transport, send } = withStoryEvents(base);
		const app = createApp(transport);
		const stories = await base.commands.storyListV1(false);
		vi.spyOn(base.commands, "storyListV1").mockResolvedValueOnce(stories.map(s => ({ ...s, restoreGeneration: undefined })));
		const asked = vi.spyOn(base.commands, "storyListPeopleV1");
		await app.load();
		expect(app.restoreGeneration).toBeNull();
		expect(asked).toHaveBeenCalledTimes(1);
		const people = await base.commands.storyListPeopleV1(false);
		asked.mockClear().mockResolvedValue(people.map(p => ({ ...p, name: `${p.name} 복원` })));
		send({ kind: "restoreChanged", visibilityEpoch: "2", restoreGeneration: "2" });
		expect(app.restoreGeneration).toBe("2");
		await waitFor(() => expect(asked).toHaveBeenCalledTimes(1));
		await waitFor(() => expect(app.people.length).toBeGreaterThan(0));
		await waitFor(() => expect(app.people.every(p => p.name.endsWith(" 복원"))).toBe(true));
		app.destroy();
	});
});
