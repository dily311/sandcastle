import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { TaskTransport } from "$/lib/ipc/transport";
import { toasts } from "$/ui/notices.svelte";
import { setNarrow } from "../../vitest.setup";
import App from "./App.svelte";
import type { Music } from "./music.svelte";

const players = vi.hoisted(() => [] as Music[]);
let lastPlayedMedia: HTMLMediaElement | null = null;
vi.mock("./music.svelte", async original => {
	const real = await original<typeof import("./music.svelte")>();
	return {
		...real,
		createMusic: (deps: Parameters<typeof real.createMusic>[0]) => {
			const made = real.createMusic(deps);
			vi.spyOn(made, "syncStory");
			vi.spyOn(made, "leaveStory");
			players.push(made);
			return made;
		},
	};
});

beforeEach(() => {
	history.replaceState(null, "", "#/");
	localStorage.clear();
	setNarrow(false);
	players.length = 0;
	lastPlayedMedia = null;
	const pausedMap = new WeakMap<HTMLMediaElement, boolean>();
	vi.spyOn(HTMLMediaElement.prototype, "paused", "get").mockImplementation(function (this: HTMLMediaElement) {
		return pausedMap.get(this) ?? true;
	});
	vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(async function (this: HTMLMediaElement) {
		lastPlayedMedia = this;
		pausedMap.set(this, false);
		this.onplaying?.(new Event("playing"));
	});
	vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(function (this: HTMLMediaElement) {
		pausedMap.set(this, true);
		this.onpause?.(new Event("pause"));
	});
	vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(() => {});
});
afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
	toasts.length = 0;
});

async function open(hash: string, transport: TaskTransport = createMockTransport()) {
	history.replaceState(null, "", hash);
	render(App, { transport });
	await waitFor(() => expect(headerEl()).not.toBeNull());
	const mainEl = screen.getByRole("main");
	return { transport, mainEl, main: within(mainEl) };
}
/** What a desktop shows of the music, at its lower corner. */
const status = () =>
	waitFor(() => {
		const el = document.querySelector<HTMLElement>("[data-music-control].status");
		expect(el).not.toBeNull();
		return el!;
	});
const headerEl = () => document.querySelector<HTMLElement>("[data-region=header]")!;

function observePlayer() {
	let intersect!: (ratio: number) => void;
	let resize!: () => void;
	vi.stubGlobal("IntersectionObserver", class {
		constructor(private callback: IntersectionObserverCallback) {}
		observe(element: Element) {
			if (element.matches(".screen")) intersect = ratio => this.callback([{ intersectionRatio: ratio } as IntersectionObserverEntry], this as unknown as IntersectionObserver);
		}
		disconnect() {}
		unobserve() {}
	});
	vi.stubGlobal("ResizeObserver", class {
		constructor(private callback: ResizeObserverCallback) {}
		observe(element: Element) {
			if (element.matches(".screen")) resize = () => this.callback([], this as unknown as ResizeObserver);
		}
		disconnect() {}
		unobserve() {}
	});
	return { intersect: (ratio: number) => intersect(ratio), resize: () => resize() };
}

describe("음악 플레이어", () => {
	it("음악 위젯 열기와 닫기는 플레이어 컨텍스트 메뉴와 키보드로만 실행한다", async () => {
		vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
		const transport: TaskTransport = createMockTransport();
		transport.window = {
			framed: async () => true, maximized: async () => false,
			minimize: async () => {}, toggleMaximize: async () => {}, close: async () => {},
			onResized: async () => () => {},
		};
		await transport.commands.appSettingsSetV1({ music: { ...(await transport.commands.appSettingsGetV1()).music, alwaysShown: true } });
		const opened = vi.spyOn(transport.commands, "musicWidgetSetOpenV1");
		await open("#/stories", transport);
		await screen.findByRole("link", { name: "Bookstore Saturday" }, { timeout: 10000 });
		const trigger = within(await status()).getByRole("button", { name: "음악 플레이어" });
		expect(screen.queryByRole("button", { name: "음악 위젯 열기" })).toBeNull();
		await fireEvent.contextMenu(trigger, { clientX: 100, clientY: 100 });
		await fireEvent.click(await screen.findByRole("menuitem", { name: "음악 위젯 열기" }));
		await waitFor(() => expect(opened).toHaveBeenCalledWith(true, expect.objectContaining({ status: "idle" })));
		await fireEvent.keyDown(trigger, { key: "ContextMenu" });
		await fireEvent.click(await screen.findByRole("menuitem", { name: "음악 위젯 닫기" }));
		await waitFor(() => expect(opened).toHaveBeenLastCalledWith(false, null));
		await fireEvent.click(trigger);
		const player = await screen.findByRole("dialog", { name: "음악 플레이어" });
		expect(within(player).queryByRole("button", { name: "음악 위젯 열기" })).toBeNull();
		await fireEvent.contextMenu(within(player).getByText("재생 중인 곡 없음"), { clientX: 100, clientY: 100 });
		expect(await screen.findByRole("menuitem", { name: "음악 위젯 열기" })).toBeInTheDocument();
	});

	it("이미 재생 중인 로컬 곡을 위젯 열기와 다시 열기에서 그대로 전달한다", async () => {
		vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Windows");
		const transport: TaskTransport = createMockTransport();
		transport.window = { framed: async () => true, maximized: async () => false, minimize: async () => {}, toggleMaximize: async () => {}, close: async () => {}, onResized: async () => () => {} };
		const c = transport.commands;
		const track = await c.musicTrackAddLocalV1("C:\\Synthetic\\one.mp3");
		await c.musicTrackUpdateV1(track.id, "One", "Artist", "Album", []);
		const other = await c.musicTrackAddLocalV1("C:\\Synthetic\\two.mp3");
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, fadeMs: 0 } });
		await open("#/stories", transport);
		await screen.findByRole("link", { name: "Bookstore Saturday" }, { timeout: 10000 });
		const music = players[0];
		await music.refresh();
		await music.playTrack(track.id, [track.id, other.id]);
		await waitFor(() => { expect(music.manualStatusKind).toBe("playing"); expect(lastPlayedMedia).not.toBeNull(); });
		const media = lastPlayedMedia!;
		Object.defineProperty(media, "duration", { value: 90, configurable: true });
		media.currentTime = 23;
		media.dispatchEvent(new Event("durationchange"));
		media.dispatchEvent(new Event("timeupdate"));
		const generation = music.switchGen;
		const playCalls = vi.mocked(media.play).mock.calls.length;
		const selectMenu = async (label: string) => {
			await fireEvent.contextMenu(within(await status()).getByRole("button", { name: /음악 플레이어/ }));
			await fireEvent.click(await screen.findByRole("menuitem", { name: label }));
		};
		await selectMenu("음악 위젯 열기");
		await waitFor(async () => expect((await c.musicWidgetPollV1()).snapshot).toMatchObject({ title: "One", artist: "Artist · Album", status: "playing", position: 23, duration: 90, canPause: true, canSkip: true }));
		expect(music.switchGen).toBe(generation);
		expect(lastPlayedMedia).toBe(media);
		expect(vi.mocked(media.play).mock.calls.length).toBe(playCalls);
		await selectMenu("음악 위젯 닫기");
		await waitFor(async () => expect((await c.musicWidgetPollV1()).snapshot).toBeNull());
		music.pause();
		await waitFor(() => expect(music.manualStatusKind).toBe("paused"));
		await selectMenu("음악 위젯 열기");
		await waitFor(async () => expect((await c.musicWidgetPollV1()).snapshot).toMatchObject({ title: "One", status: "paused", canPlay: true, position: 23, duration: 90 }));
		expect(lastPlayedMedia).toBe(media);
		expect(vi.mocked(media.play).mock.calls.length).toBe(playCalls);
		expect(music.manualQueue.map(item => item.key)).toEqual([music.manualCurrent?.key, "track:" + other.id]);
	});

	it("플레이어 고정은 제목 우클릭으로 바꾸고 외부 클릭은 고정한 경우에만 무시한다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const song = await c.musicTrackAddLocalV1("C:\\Music\\one.mp3");
		await c.musicTrackUpdateV1(song.id, "one", "", "", []);
		await open("#/stories", transport);
		const music = players[0];
		await music.refresh();
		await music.playTrack(song.id);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: one" }));
		const dialog = await screen.findByRole("dialog", { name: "음악 플레이어: one" });
		await fireEvent.contextMenu(within(dialog).getByText("one"));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "플레이어 고정" }));
		await fireEvent.pointerDown(document.body);
		expect(dialog).toBeInTheDocument();
		await fireEvent.contextMenu(within(dialog).getByText("one"));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "플레이어 고정 해제" }));
		await fireEvent.pointerDown(document.body);
		expect(dialog).not.toBeInTheDocument();
	});
	it("음악은 보관함 탭이 아니라 설정에서 관리하고 폴더별 목록을 재생한다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const folder = (await c.musicPickFolderV1(true))!;
		await c.musicFolderRescanV1(folder.id);
		await c.musicTrackAddLocalV1("C:\\Music\\other.mp3");
		const { main } = await open("#/library", transport);
		await main.findByRole("tab", { name: "이미지" });
		expect(main.queryByRole("tab", { name: "음악" })).toBeNull();
		await fireEvent.click(await screen.findByRole("button", { name: "설정" }));
		const settings = within(await screen.findByRole("dialog", { name: "설정" }, { timeout: 10000 }));
		await fireEvent.click(within(await settings.findByRole("navigation", { name: "설정 목록" })).getByRole("link", { name: "음악" }));
		expect(await settings.findByRole("heading", { name: "플레이어" })).toBeInTheDocument();
		expect(settings.queryByRole("combobox", { name: "음악 폴더" })).toBeNull();
		await fireEvent.click(await settings.findByRole("button", { name: "곡 관리" }));
		const folders = await settings.findByRole("combobox", { name: "음악 폴더" });
		await fireEvent.change(folders, { target: { value: folder.id } });
		expect(await settings.findByRole("button", { name: "first 재생" })).toBeInTheDocument();
		expect(settings.queryByRole("button", { name: "other 재생" })).toBeNull();
		await fireEvent.click(settings.getByRole("button", { name: "first 재생" }));
		expect(players[0].queue.map(item => item.title)).toEqual(["first", "second"]);
	});

	it("재생목록이 끝난 뒤 플레이어에서 다시 재생해도 다른 폴더의 곡은 섞이지 않는다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, fadeMs: 0 } });
		const one = await c.musicTrackAddLocalV1("C:\\Music\\List\\one.mp3");
		const two = await c.musicTrackAddLocalV1("C:\\Music\\List\\two.mp3");
		const outside = await c.musicTrackAddLocalV1("C:\\Music\\Other\\outside.mp3");
		for (const track of [one, two, outside]) await c.musicTrackUpdateV1(track.id, track.title, "", "", []);
		const list = await c.musicPlaylistUpsertV1(null, "밤", [one.id, two.id]);
		await open("#/stories", transport);
		const music = players[0];
		await music.refresh();
		await music.playPlaylist(list.id);
		await waitFor(() => expect(music.playing).toBe(true));
		const finish = () => lastPlayedMedia!.dispatchEvent(new Event("ended"));
		finish();
		await waitFor(() => expect(music.current?.title).toBe("two"));
		await waitFor(() => expect(music.playing).toBe(true));
		finish();
		await waitFor(() => expect(music.current).toBeNull());
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어" }));
		await fireEvent.click(player.getByRole("button", { name: "재생목록" }));
		expect(player.getByRole("combobox", { name: "재생목록" })).toHaveDisplayValue("밤");
		expect(player.getAllByRole("listitem").map(row => row.textContent?.trim())).toEqual(["one", "two"]);
		await fireEvent.click(player.getByRole("button", { name: "재생" }));
		await waitFor(() => expect(music.current?.title).toBe("one"));
		expect(music.queue.map(item => item.title)).toEqual(["one", "two"]);
	});

	it("좁은 비대화 화면에서도 재생목록이 끝난 뒤 재생 버튼으로 같은 목록을 다시 시작한다", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		const c = transport.commands;
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, fadeMs: 0 } });
		const one = await c.musicTrackAddLocalV1("C:\\Music\\List\\one.mp3");
		const two = await c.musicTrackAddLocalV1("C:\\Music\\List\\two.mp3");
		const outside = await c.musicTrackAddLocalV1("C:\\Music\\Other\\outside.mp3");
		for (const track of [one, two, outside]) await c.musicTrackUpdateV1(track.id, track.title, "", "", []);
		const list = await c.musicPlaylistUpsertV1(null, "밤", [one.id, two.id]);
		const { mainEl } = await open("#/stories", transport);
		const music = players[0];
		await music.refresh();
		await music.playPlaylist(list.id);
		await waitFor(() => expect(music.playing).toBe(true));
		lastPlayedMedia!.dispatchEvent(new Event("ended"));
		await waitFor(() => expect(music.current?.title).toBe("two"));
		await waitFor(() => expect(music.playing).toBe(true));
		lastPlayedMedia!.dispatchEvent(new Event("ended"));
		await waitFor(() => expect(music.current).toBeNull());
		expect(music.queue.map(item => item.title)).toEqual(["one", "two"]);
		const bar = await waitFor(() => {
			const control = mainEl.querySelector<HTMLElement>(".music-bar [data-music-control]");
			expect(control).not.toBeNull();
			return control!;
		});
		await fireEvent.click(within(bar).getByRole("button", { name: "재생" }));
		await waitFor(() => expect(music.current?.title).toBe("one"));
		expect(music.queue.map(item => item.title)).toEqual(["one", "two"]);
	});

	it("BGM이 재개되어도 개인 플레이어에서 끝난 재생목록을 다시 시작할 수 있다", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		const c = transport.commands;
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, fadeMs: 0 } });
		const mine = await c.musicTrackAddLocalV1("C:\\Music\\mine.mp3");
		const bgm = await c.musicTrackAddLocalV1("C:\\Music\\bgm.mp3");
		for (const track of [mine, bgm]) await c.musicTrackUpdateV1(track.id, track.title, "", "", []);
		const list = await c.musicPlaylistUpsertV1(null, "밤", [mine.id]);
		await c.storyUpdateV1({ id: "story-root", metaPatchJson: JSON.stringify({ bgm: { enabled: true, autoSwitch: true, defaultTrackId: bgm.id, defaultPlaylistId: null, defaultFallback: null, cues: [] } }), expectedVisibilityEpoch: null, expectedRestoreGeneration: null });
		await open("#/story/story-root", transport);
		const music = players[0];
		await waitFor(() => expect(music.current?.title).toBe("bgm"));
		await music.playPlaylist(list.id);
		await waitFor(() => expect(music.playing).toBe(true));
		lastPlayedMedia!.dispatchEvent(new Event("ended"));
		await waitFor(() => expect(music.current?.title).toBe("bgm"));
		const personal = await screen.findByRole("button", { name: "음악 플레이어" });
		expect(personal).not.toHaveTextContent("bgm");
		await fireEvent.click(personal);
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어" }));
		await fireEvent.click(player.getByRole("button", { name: "재생" }));
		await waitFor(() => expect(music.current?.title).toBe("mine"));
		expect(music.manualQueue.map(item => item.title)).toEqual(["mine"]);
	});

	it("Android는 화면 키보드와 뷰포트 이동에 맞춰 재생 영역을 갱신한다", async () => {
		const { intersect } = observePlayer();
		vi.spyOn(navigator, "userAgent", "get").mockReturnValue("Android");
		const viewport = Object.assign(new EventTarget(), { width: 360, height: 600, offsetLeft: 0, offsetTop: 0 });
		vi.stubGlobal("visualViewport", viewport);
		const transport = createMockTransport();
		const c = transport.commands;
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, allowYoutubeEmbed: true } });
		const song = await c.musicTrackAddYoutubeV1("https://youtu.be/dQw4w9WgXcQ", "노래");
		const start = vi.spyOn(c, "musicYtOpenV1");
		const control = vi.spyOn(c, "musicYtControlV1");
		await open("#/stories", transport);
		const music = players[0];
		await music.refresh();
		await music.playTrack(song.id);
		await waitFor(() => expect(document.querySelector(".dock .screen")).toBeInTheDocument());
		const element = document.querySelector<HTMLElement>(".dock .screen")!;
		vi.spyOn(element, "getBoundingClientRect").mockReturnValue(new DOMRect(30, 200, 210, 210));
		expect(start).not.toHaveBeenCalled();
		intersect(1);
		expect(start).toHaveBeenCalledWith(expect.objectContaining({ bounds: { x: 30, y: 200, width: 210, height: 210 } }));
		viewport.offsetTop = 50;
		viewport.dispatchEvent(new Event("scroll"));
		expect(control).toHaveBeenCalledWith(expect.objectContaining({ action: { kind: "bounds", value: { x: 30, y: 150, width: 210, height: 210 } } }));
		viewport.offsetLeft = 55;
		viewport.offsetTop = 220;
		viewport.dispatchEvent(new Event("scroll"));
		expect(control).toHaveBeenLastCalledWith(expect.objectContaining({ action: { kind: "bounds", value: { x: -25, y: -20, width: 210, height: 210 } } }));
		viewport.offsetTop = 50;
		viewport.height = 230;
		viewport.dispatchEvent(new Event("resize"));
		expect(control).toHaveBeenLastCalledWith(expect.objectContaining({ action: { kind: "pause" } }));
	});

	it("버퍼링 중 팝오버에서 일시정지하면 늦은 응답이 재생되지 않는다", async () => {
		const transport = createMockTransport();
		const song = await transport.commands.musicTrackAddLocalV1("C:\\Music\\theme.mp3");
		await open("#/stories", transport);
		const music = players[0];
		await music.refresh();
		let finish!: (token: string) => void;
		vi.spyOn(transport.commands, "musicStreamTokenV1").mockImplementationOnce(() => new Promise(resolve => (finish = resolve)));
		const starting = music.playTrack(song.id);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: theme" }));
		const dialog = within(await screen.findByRole("dialog", { name: "음악 플레이어: theme" }));
		await fireEvent.click(dialog.getByRole("button", { name: "일시정지" }));
		finish("a".repeat(64));
		await starting;
		expect(dialog.getByRole("button", { name: "재생" })).toBeInTheDocument();
		expect(music.paused).toBe(true);
		expect(HTMLMediaElement.prototype.play).not.toHaveBeenCalled();
	});

	it("로컬 곡 메뉴는 선택한 곡의 폴더를 열고 재생 상태를 유지한다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const personal = await c.musicTrackAddLocalV1("C:\\Synthetic\\personal.mp3");
		const bgm = await c.musicTrackAddLocalV1("C:\\Synthetic\\background.mp3");
		await c.musicBgmAdoptV1([bgm.id], []);
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, autoplayInStory: true, fadeMs: 0 } });
		const active = c.storyActiveBgmV1;
		vi.spyOn(c, "storyActiveBgmV1").mockImplementation(async input => ({ ...(await active(input)), kind: "default", trackId: bgm.id }));
		await open("#/story/story-root", transport);
		await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 });
		const music = players[0];
		await music.refresh();
		await music.syncStory("story-root", null);
		await waitFor(() => expect(music.current?.title).toBe("background"));
		await music.playTrack(personal.id);
		await waitFor(() => expect(music.manualStatusKind).toBe("playing"));
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: personal" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: personal" }));
		expect(player.queryByRole("button", { name: "개인 음악 정지" })).toBeNull();
		await fireEvent.click(player.getByRole("button", { name: "일시정지" }));
		await waitFor(() => expect(music.manualStatusKind).toBe("paused"));
		expect(music.manualActive).toBe(true);
		expect(music.current?.title).toBe("personal");
		await fireEvent.contextMenu(player.getByText("personal"));
		const reveal = vi.spyOn(c, "musicRevealTrackV1");
		const action = await screen.findByRole("menuitem", { name: "원래 폴더에서 보기" });
		expect(screen.queryByRole("menuitem", { name: "개인 음악 정지" })).toBeNull();
		await fireEvent.click(action);
		expect(reveal).toHaveBeenCalledWith(personal.id);
		expect(music.manualStatusKind).toBe("paused");
		await music.stop();
		await waitFor(() => expect(music.current?.title).toBe("background"));
		expect(music.manualActive).toBe(false);
	});
	it("윗줄에는 음악 컨트롤이 없고, 쉬고 있을 때는 다른 화면에도 하단 바가 없다", async () => {
		const { mainEl } = await open("#/stories");
		expect(headerEl().querySelector("[data-music-control]")).toBeNull();
		expect(mainEl.querySelector("[data-music-control]")).toBeNull();
	});

	it("곡을 틀면 구석에 곡 이름만 나타나고, 누르면 플레이어 창이 열리며 음량이 저장된다. 이야기에서는 오른쪽 사이드바의 구석에 있다", async () => {
		const { transport, mainEl } = await open("#/library");
		location.hash = "#/settings/music";
		const settings = within(await screen.findByRole("dialog", { name: "설정" }));
		await fireEvent.click(await settings.findByRole("button", { name: "폴더 선택" }));
		expect(await settings.findByText("2곡 · C:\\Music\\Preview")).toBeInTheDocument();
		await fireEvent.click(await settings.findByRole("button", { name: "곡 관리" }));
		await fireEvent.click(await settings.findByRole("button", { name: "음악 추가" }));
		expect(settings.getAllByRole("menuitem").map(x => x.textContent?.trim())).toEqual(["로컬 음악 업로드…", "YouTube 음악 추가"]);
		await fireEvent.click(await settings.findByRole("button", { name: "음악 추가" }));
		expect(settings.queryByRole("button", { name: "폴더 선택" })).toBeNull();
		expect(await settings.findAllByText("빗소리 모음")).toHaveLength(2);
		await fireEvent.click(await settings.findByRole("button", { name: "first 재생" }));
		await fireEvent.click(settings.getByRole("button", { name: "설정 닫기" }));
		expect(headerEl().querySelector("[data-music-control]")).toBeNull();
		const bar = await status();
		expect(mainEl).toContainElement(bar);
		expect(bar).toHaveTextContent("first · 빗소리 모음");
		expect(within(bar).getAllByRole("button")).toHaveLength(1);
		const trigger = within(bar).getByRole("button", { name: "음악 플레이어: first" });
		await fireEvent.click(trigger);
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: first" }));
		expect(player.queryByRole("list")).toBeNull();
		expect(player.queryByRole("button", { name: "개인 음악 정지" })).toBeNull();
		await fireEvent.click(player.getByRole("button", { name: "재생목록" }));
		expect(player.queryByText("로컬")).toBeNull();
		expect(within(player.getByRole("region", { name: "음악 플레이어" })).getByText("빗소리 모음")).toBeInTheDocument();
		expect(player.getByRole("list")).toHaveTextContent("second");
		await fireEvent.change(player.getByRole("slider", { name: "음량" }), { target: { value: "35" } });
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).music.volume).toBe(35));
		await fireEvent.click(player.getByRole("button", { name: "반복 안 함" }));
		expect(player.getByRole("button", { name: "전체 반복" })).toHaveAttribute("aria-pressed", "true");
		const picked = vi.spyOn(transport.commands, "musicPickFilesV1");
		await fireEvent.click(player.getByRole("button", { name: "음악 추가" }));
		await fireEvent.click(player.getByRole("menuitem", { name: "로컬 음악 업로드…" }));
		await waitFor(() => expect(picked).toHaveBeenCalledOnce());
		await fireEvent.click(player.getByRole("button", { name: "설정에서 관리" }));
		const managed = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(await managed.findByRole("button", { name: "음악 추가" })).toBeInTheDocument();
		await fireEvent.click(managed.getByRole("button", { name: "설정 닫기" }));
		await waitFor(() => expect(location.hash).toBe("#/library"));
		location.hash = "#/stories";
		await fireEvent.click(await screen.findByRole("link", { name: "Bookstore Saturday" }));
		const side = await screen.findByRole("complementary", { name: "이야기 정보" });
		await waitFor(() => expect(side.querySelector(".status")).not.toBeNull());
		expect(document.querySelectorAll("[data-music-control]")).toHaveLength(1);
		await fireEvent.click(screen.getByRole("button", { name: "오른쪽 사이드바 닫기" }));
		await waitFor(() => expect(mainEl.querySelector(".status")).not.toBeNull());
	});

	it("폰의 이야기에서는 입력창 바로 위에 곡 제목·아티스트 바가 보이고, 재생 버튼은 창을 열지 않고 토글하며 위장 모드에서 숨는다", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		const folder = (await transport.commands.musicPickFolderV1(true))!;
		await transport.commands.musicFolderRescanV1(folder.id);
		const first = (await transport.commands.musicLibraryGetV1()).tracks.find(t => t.title === "first")!;
		await transport.commands.musicTrackUpdateV1(first.id, "젖은 봉투", "연안 악단", "밤비", []);
		const { mainEl } = await open("#/story/story-root", transport);
		const music = players[0];
		await music.refresh();
		await music.playTrack(first.id);
		const bar = await waitFor(() => {
			const el = mainEl.querySelector<HTMLElement>(".below [data-music-control]");
			expect(el).not.toBeNull();
			return el!;
		});
		const composer = mainEl.querySelector<HTMLElement>("[data-region=composer]")!;
		expect(bar.compareDocumentPosition(composer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
		expect(headerEl().querySelector("[data-music-control]")).toBeNull();
		expect(within(bar).getByText("젖은 봉투")).toBeInTheDocument();
		expect(within(bar).getByText("연안 악단 · 밤비")).toBeInTheDocument();

		const pause = await within(bar).findByRole("button", { name: "일시정지" });
		await fireEvent.click(pause);
		expect(screen.queryByRole("dialog", { name: /음악 플레이어/ })).toBeNull();
		expect(await within(bar).findByRole("button", { name: "재생" })).toBeInTheDocument();
		await fireEvent.click(within(bar).getByRole("button", { name: "재생" }));
		expect(screen.queryByRole("dialog", { name: /음악 플레이어/ })).toBeNull();

		await fireEvent.click(within(bar).getByRole("button", { name: "음악 플레이어: 젖은 봉투" }));
		expect(await screen.findByRole("dialog", { name: "음악 플레이어: 젖은 봉투" })).toBeInTheDocument();
		cleanup();

		await transport.commands.notifySetSettingsV1({ ...(await transport.commands.notifyGetSettingsV1()), disguiseMode: true });
		localStorage.clear();
		await open("#/story/story-root", transport);
		expect(document.querySelector("[data-music-control]")).toBeNull();
		expect(headerEl().querySelector("[data-music-control]")).toBeNull();
	});

	it("폰에서는 이야기 BGM이 켜져 있으면 재생 중인 곡이 없어도 입력창 위에 빈 바가 보이고, YouTube 도크는 최소 크기를 지킨다", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		await transport.commands.appSettingsSetV1({ music: { ...(await transport.commands.appSettingsGetV1()).music, allowYoutubeEmbed: true } });
		const { intersect, resize } = observePlayer();
		const song = await transport.commands.musicTrackAddYoutubeV1("https://youtu.be/dQw4w9WgXcQ?t=90", "비 오는 밤");
		await transport.commands.storyUpdateV1({ id: "story-root", metaPatchJson: JSON.stringify({ bgm: { enabled: true, autoSwitch: true, defaultTrackId: null, defaultPlaylistId: null, defaultFallback: null, cues: [] } }), expectedVisibilityEpoch: null, expectedRestoreGeneration: null });
		const { mainEl } = await open("#/story/story-root", transport);
		const bar = await waitFor(() => {
			const el = mainEl.querySelector<HTMLElement>(".below [data-music-control]");
			expect(el).not.toBeNull();
			return el!;
		});
		expect(within(bar).getByText("음악 플레이어")).toBeInTheDocument();
		expect(within(bar).getByRole("button", { name: "재생" })).toBeDisabled();
		await fireEvent.click(within(bar).getByRole("button", { name: "음악 플레이어" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어" }));
		expect(player.getByText("재생 중인 곡 없음")).toBeInTheDocument();

		const music = players[0];
		await music.refresh();
		await music.playTrack(song.id);
		const dock = await waitFor(() => {
			const el = document.querySelector<HTMLElement>("[data-music-control].dock");
			expect(el).not.toBeNull();
			return el!;
		});
		const playerScreen = dock.querySelector<HTMLElement>(".screen")!;
		const rect = vi.spyOn(playerScreen, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 210, 199));
		const frame = playerScreen.querySelector("iframe")!;
		const post = vi.spyOn(frame.contentWindow!, "postMessage").mockImplementation(() => {});
		await fireEvent.load(frame);
		intersect(1);
		expect(post).not.toHaveBeenCalled();
		intersect(0.5);
		rect.mockReturnValue(new DOMRect(0, 0, 210, 200));
		resize();
		expect(post).not.toHaveBeenCalled();
		intersect(0.51);
		expect(post).toHaveBeenCalledWith(expect.objectContaining({ cmd: "open", autoplay: true }), expect.any(String));
		intersect(0.5);
		music.resume();
		expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ cmd: "pause" }), expect.any(String));
		// Asked for while it was out of sight, it plays once it is back.
		intersect(1);
		expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ cmd: "play" }), expect.any(String));

		// The player keeps room for the video, and gets it without the frame loading anew.
		const opened = await screen.findByRole("dialog", { name: "음악 플레이어: 비 오는 밤" });
		vi.spyOn(opened.querySelector(".video")!, "getBoundingClientRect").mockReturnValue(new DOMRect(40, 50, 320, 200));
		await waitFor(() => expect(dock).toHaveStyle({ left: "40px", top: "50px", width: "320px", height: "200px" }));
		expect(dock.querySelector("header")).toBeNull();
		expect(dock.querySelector("iframe")).toBe(frame);
		await fireEvent.keyDown(opened, { key: "Escape" });
		await waitFor(() => expect(dock.querySelector("header")).not.toBeNull());
		expect(dock.getAttribute("style")).toBeNull();
		expect(dock.querySelector("iframe")).toBe(frame);

		// The line with the title carries it, and it stays where it was put.
		vi.spyOn(dock, "getBoundingClientRect").mockReturnValue(new DOMRect(100, 100, 200, 228));
		const title = within(dock).getByRole("group", { name: /^끌어서 옮기기/, hidden: true });
		title.setPointerCapture = () => {};
		await fireEvent.pointerDown(title, { button: 0, clientX: 110, clientY: 110 });
		await fireEvent.pointerMove(title, { clientX: 310, clientY: 160 });
		await fireEvent.lostPointerCapture(title);
		await fireEvent.pointerMove(title, { clientX: 0, clientY: 0 });
		expect(dock).toHaveStyle({ left: "300px", top: "150px" });
		expect(JSON.parse(localStorage.getItem("sandcastle.layout")!).dock).toEqual({ x: 300, y: 150 });
		await fireEvent.dblClick(title);
		expect(dock.getAttribute("style")).toBeNull();
	});
});

describe("설정의 음악", () => {
	it("이름과 제목이 같아도 경로가 다른 파일은 모두 목록에 나오고, 저마다 제 앨범 그림을 보인다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const files = [await c.musicTrackAddLocalV1("C:\\Music\\A\\song.mp3"), await c.musicTrackAddLocalV1("C:\\Music\\B\\song.mp3"), await c.musicTrackAddLocalV1("C:\\Music\\C\\song.mp3")];
		for (const { id } of files) await c.musicTrackUpdateV1(id, "노래", "가브리엘", "", []);
		vi.spyOn(c, "musicTrackArtV1").mockImplementation(async id => (id === files[2].id ? null : btoa(id)));
		await open("#/settings/music/tracks", transport);
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(await main.findAllByRole("button", { name: "노래 재생" })).toHaveLength(3);
		const rows = within(main.getByRole("list", { name: "곡" })).getAllByRole("listitem");
		await waitFor(() => expect(rows.map(row => row.querySelector("img")?.src)).toEqual([...files.slice(0, 2).map(({ id }) => `data:image/jpeg;base64,${btoa(id)}`), undefined]));
	});

	it("앨범 아트를 우클릭해 다른 이미지로 바꾸고, 보일 부분을 고르고, 원래대로 되돌린다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const song = await c.musicTrackAddLocalV1("C:\\Music\\theme.mp3");
		const { sha256 } = await c.blobPutV1({ mimeType: "image/png", dataB64: "iVBORw0KGgo=" });
		await c.musicTrackArtSetV1(song.id, { blobSha256: sha256, x: 50, y: 50, zoom: 100 });
		const file = vi.spyOn(c, "musicTrackArtV1").mockResolvedValue("QQ==");
		URL.createObjectURL ??= () => "blob:picture";
		vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:chosen");
		await open("#/settings/music/tracks", transport);
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		const art = () => main.getByRole("list", { name: "곡" }).querySelector("img");
		await waitFor(() => expect(art()?.src).toBe("blob:chosen"));
		expect(file).not.toHaveBeenCalled();

		await fireEvent.contextMenu(art()!);
		const menu = within(await screen.findByRole("menu", { name: "앨범 아트 메뉴" }));
		expect(menu.getAllByRole("menuitem").map(x => x.textContent?.trim())).toEqual(["이미지 교체…", "표시 위치 변경…", "원래 이미지로"]);
		await fireEvent.click(menu.getByRole("menuitem", { name: "표시 위치 변경…" }));
		const dialog = within(await screen.findByRole("dialog", { name: "앨범 아트 표시 위치" }));
		await fireEvent.keyDown(dialog.getByRole("button", { name: "끌어서 위치 옮기기" }), { key: "ArrowRight" });
		await fireEvent.change(dialog.getByRole("slider", { name: "크기" }), { target: { value: "150" } });
		await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
		await waitFor(async () => expect((await c.musicLibraryGetV1()).tracks[0].art).toEqual({ blobSha256: sha256, x: 55, y: 50, zoom: 150 }));

		await fireEvent.contextMenu(art()!);
		await fireEvent.click(await screen.findByRole("menuitem", { name: "원래 이미지로" }));
		await waitFor(() => expect(art()?.src).toBe("data:image/jpeg;base64,QQ=="));
		expect(file).toHaveBeenCalledWith(song.id, false);
	});

	it("플레이어에서 재생목록을 고르면 그 목록을 틀고, 큰 앨범 아트는 큰 그림으로 묻는다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const [one, two] = [await c.musicTrackAddLocalV1("C:\\Music\\one.mp3"), await c.musicTrackAddLocalV1("C:\\Music\\two.mp3")];
		const list = await c.musicPlaylistUpsertV1(null, "전투", [two.id]);
		const file = vi.spyOn(c, "musicTrackArtV1");
		await open("#/library", transport);
		const music = players[0];
		await music.refresh();
		await music.playTrack(one.id, [one.id, two.id]);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: one" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: one" }));
		await fireEvent.click(player.getByRole("button", { name: "재생목록" }));
		const titles = () => player.getAllByRole("listitem").map(row => row.textContent?.trim());
		expect(titles()).toEqual(["one", "two"]);
		await fireEvent.click(player.getByRole("button", { name: "재생목록에서 검색" }));
		const search = player.getByRole("searchbox", { name: "재생목록에서 검색" });
		expect(search).toHaveFocus();
		await fireEvent.input(search, { target: { value: "TW" } });
		expect(titles()).toEqual(["two"]);
		await fireEvent.click(player.getByRole("button", { name: "two" }));
		await waitFor(() => expect(music.current?.title).toBe("two"));
		expect(music.queue).toHaveLength(2);
		await fireEvent.keyDown(search, { key: "Escape" });
		expect(player.queryByRole("searchbox")).toBeNull();
		expect(titles()).toEqual(["one", "two"]);
		await music.playTrack(one.id, [one.id, two.id]);
		const choice = await screen.findByRole("combobox", { name: "재생목록" });
		expect(choice).toHaveDisplayValue("모든 곡");
		expect(file).toHaveBeenCalledWith(one.id, true);
		await fireEvent.change(choice, { target: { value: list.id } });
		await waitFor(() => expect(music.current?.title).toBe("two"));
		expect(screen.getByRole("combobox", { name: "재생목록" })).toHaveDisplayValue("전투");
		await music.playTrack(one.id);
		await waitFor(() => expect(screen.getByRole("combobox", { name: "재생목록" })).toHaveDisplayValue("지금 듣는 곡"));
	});

	it("항상 표시를 켜면 쉬고 있을 때도 구석에 있고, 거기서 곡을 골라 튼다. 펼친 목록과 정렬은 다음에도 그대로다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		for (const [path, title] of [["b", "나"], ["a", "가"], ["c", "다"]]) await c.musicTrackUpdateV1((await c.musicTrackAddLocalV1(`C:\\Music\\${path}.mp3`)).id, title, "", "", []);
		const first = await open("#/stories", transport);
		expect(document.querySelector(".status")).toBeNull();
		await c.appSettingsSetV1({ music: { ...(await c.appSettingsGetV1()).music, alwaysShown: true } });
		cleanup();
		players.length = 0;
	lastPlayedMedia = null;
		expect(first).toBeDefined();

		await open("#/stories", transport);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어" }));
		expect(player.getByText("재생 중인 곡 없음")).toBeInTheDocument();
		await fireEvent.click(player.getByRole("button", { name: "재생목록" }));
		const titles = () => player.getAllByRole("listitem").map(row => row.textContent?.trim());
		await waitFor(() => expect(titles()).toEqual(["나", "가", "다"]));
		await fireEvent.click(player.getByRole("button", { name: "정렬" }));
		await fireEvent.click(player.getByRole("menuitemradio", { name: "제목순" }));
		expect(titles()).toEqual(["가", "나", "다"]);
		await fireEvent.click(player.getByRole("button", { name: "나" }));
		const music = players[0];
		await waitFor(() => expect(music.current?.title).toBe("나"));
		expect(music.queue.map(item => item.title)).toEqual(["가", "나", "다"]);
		await music.next();
		expect(music.current?.title).toBe("다");
		await fireEvent.click(screen.getByRole("button", { name: "정렬" }));
		await fireEvent.click(screen.getByRole("menuitemradio", { name: "기본 순서" }));
		expect(music.queue.map(item => item.title)).toEqual(["나", "가", "다"]);
		expect(music.queueIndex).toBe(2);
		expect(JSON.parse(localStorage.getItem("sandcastle.layout")!).player).toEqual({ listed: true, order: "none" });
	});

	it("작은 폰에서는 목록이 다른 창으로 뜨고, 닫으면 플레이어로 돌아온다. 재생 중인 곡이 표시된다", async () => {
		setNarrow(true);
		const transport = createMockTransport();
		const c = transport.commands;
		const [one, two] = [await c.musicTrackAddLocalV1("C:\\Music\\one.mp3"), await c.musicTrackAddLocalV1("C:\\Music\\two.mp3")];
		const { main } = await open("#/stories", transport);
		await players[0].refresh();
		await players[0].playTrack(two.id, [one.id, two.id]);
		vi.spyOn(document.documentElement, "dataset", "get").mockReturnValue({ size: "small" });
		await fireEvent.click(await main.findByRole("button", { name: "음악 플레이어: two" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: two" }));
		await fireEvent.click(player.getByRole("button", { name: "재생목록" }));
		const window = await screen.findByRole("dialog", { name: "재생목록" });
		expect(within(window).getAllByRole("listitem")).toHaveLength(2);
		expect(within(window).getByRole("button", { name: "two" })).toHaveAttribute("aria-current", "true");
		await players[0].previous();
		await waitFor(() => expect(within(window).getByRole("button", { name: "one" })).toHaveAttribute("aria-current", "true"));
		await fireEvent.keyDown(window, { key: "Escape" });
		await fireEvent.click(within(window).getByRole("button", { name: "닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "재생목록" })).toBeNull());
		expect(screen.getByRole("dialog", { name: "음악 플레이어: one" })).toBeInTheDocument();
	});

	it("플레이어의 제목이나 목록의 곡을 우클릭해 재생목록에 넣는다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const [one, two] = [await c.musicTrackAddLocalV1("C:\\Music\\one.mp3"), await c.musicTrackAddLocalV1("C:\\Music\\two.mp3")];
		localStorage.setItem("sandcastle.layout", JSON.stringify({ player: { listed: true } }));
		await open("#/stories", transport);
		await players[0].refresh();
		await players[0].playTrack(one.id, [one.id, two.id]);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: one" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: one" }));
		await fireEvent.contextMenu(player.getByRole("button", { name: "two" }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "재생목록에 추가" }));
		await fireEvent.click(screen.getByRole("menuitem", { name: "새 재생목록" }));
		const naming = within(await screen.findByRole("dialog", { name: "새 재생목록" }));
		await fireEvent.input(naming.getByRole("textbox"), { target: { value: "전투" } });
		await fireEvent.click(naming.getByRole("button", { name: "저장" }));
		const lists = async () => (await c.musicLibraryGetV1()).playlists.map(({ name, trackIds }) => [name, trackIds]);
		await waitFor(async () => expect(await lists()).toEqual([["전투", [two.id]]]));

		await fireEvent.contextMenu(within(player.getByRole("region", { name: "음악 플레이어" })).getByText("one"));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "재생목록에 추가" }));
		await fireEvent.click(await screen.findByRole("menuitemradio", { name: "전투" }));
		await waitFor(async () => expect(await lists()).toEqual([["전투", [two.id, one.id]]]));
	});

	it("폴더에서 보기 메뉴는 우클릭한 폴더 곡을 가리키고 YouTube에는 나타나지 않는다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		const folder = (await c.musicPickFolderV1(true))!;
		const [one, two] = (await c.musicFolderRescanV1(folder.id)).tracks;
		const video = await c.musicTrackAddYoutubeV1("https://youtu.be/abcdefghijk", "영상");
		const reveal = vi.spyOn(c, "musicRevealTrackV1");
		localStorage.setItem("sandcastle.layout", JSON.stringify({ player: { listed: true } }));
		await open("#/stories", transport);
		await players[0].refresh();
		await players[0].playTrack(one.id, [one.id, two.id, video.id]);
		await fireEvent.click(within(await status()).getByRole("button", { name: "음악 플레이어: first" }));
		const player = within(await screen.findByRole("dialog", { name: "음악 플레이어: first" }));
		await fireEvent.contextMenu(player.getByRole("button", { name: /^second/ }));
		await fireEvent.click(await screen.findByRole("menuitem", { name: "원래 폴더에서 보기" }));
		expect(reveal).toHaveBeenCalledWith(two.id);
		await fireEvent.contextMenu(player.getByRole("button", { name: /^영상/ }));
		await screen.findByRole("menuitem", { name: "재생목록에 추가" });
		expect(screen.queryByRole("menuitem", { name: "원래 폴더에서 보기" })).toBeNull();
	});

	it("위장 중에는 YouTube와 로컬 곡의 재생 버튼이 꺼진다", async () => {
		const transport = createMockTransport();
		const c = transport.commands;
		await c.notifySetSettingsV1({ ...(await c.notifyGetSettingsV1()), disguiseMode: true });
		const yt = await c.musicTrackAddYoutubeV1("https://youtu.be/dQw4w9WgXcQ", "노래");
		await c.musicTrackAddLocalV1("C:\\Music\\theme.mp3");
		await open("#/settings/music/tracks", transport);
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(await main.findByRole("button", { name: "노래 재생" })).toBeDisabled();
		expect(main.getByRole("button", { name: "theme 재생" })).toBeDisabled();
		await players[0].playTrack(yt.id);
		expect(document.querySelector(".dock")).toBeNull();
	});

	it("음악 탭은 글 목록과 따로 그려지고, YouTube 링크는 고치기 전에 확인한다", async () => {
		const { transport } = await open("#/settings/music/tracks");
		const listed = vi.spyOn(transport.commands, "libraryListV1");
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		expect(main.queryByRole("button", { name: "항목 추가" })).toBeNull();
		expect(listed.mock.calls.some(([kind]) => (kind as string) === "music")).toBe(false);
		expect(await main.findByText("아직 곡이 없습니다")).toBeInTheDocument();
		await fireEvent.click(main.getByRole("button", { name: "음악 추가" }));
		await fireEvent.click(main.getByRole("menuitem", { name: "YouTube 음악 추가" }));
		const dialog = within(await screen.findByRole("dialog", { name: "YouTube 음악 추가" }));
		expect(dialog.getByText(/YouTube 임베드가 꺼져 있습니다/)).toBeInTheDocument();
		const link = dialog.getByRole("textbox", { name: "YouTube 링크" });
		await fireEvent.input(link, { target: { value: "https://evil.test/watch?v=dQw4w9WgXcQ" } });
		expect(dialog.getByText("YouTube 영상 링크가 아닙니다.")).toBeInTheDocument();
		expect(dialog.getByRole("button", { name: "추가" })).toBeDisabled();
		await fireEvent.input(link, { target: { value: "https://youtu.be/dQw4w9WgXcQ?t=90" } });
		expect(dialog.getByText("영상 dQw4w9WgXcQ · 1:30부터 재생")).toBeInTheDocument();
		await fireEvent.input(dialog.getByRole("textbox", { name: "제목 (선택)" }), { target: { value: "비 오는 밤" } });
		await fireEvent.click(dialog.getByRole("button", { name: "추가" }));
		await waitFor(async () => expect((await transport.commands.musicLibraryGetV1()).tracks.map(t => t.title)).toEqual(["비 오는 밤"]));
		expect(await main.findByText("비 오는 밤")).toBeInTheDocument();
	});

	it("재생목록을 만들고 곡을 더하고 순서를 바꾼다", async () => {
		const transport = createMockTransport();
		const folder = (await transport.commands.musicPickFolderV1(true))!;
		await transport.commands.musicFolderRescanV1(folder.id);
		await open("#/settings/music/tracks", transport);
		const main = within(await screen.findByRole("dialog", { name: "설정" }));
		await fireEvent.click((await screen.findByRole("button", { name: "뒤로" })));
		await fireEvent.click(await main.findByRole("button", { name: "재생목록 관리" }));
		await fireEvent.click(main.getByRole("button", { name: "새 재생목록" }));
		const naming = within(await screen.findByRole("dialog", { name: "새 재생목록" }));
		await fireEvent.input(naming.getByRole("textbox"), { target: { value: "전투" } });
		await fireEvent.click(naming.getByRole("button", { name: "저장" }));
		await fireEvent.click(await main.findByRole("button", { name: /^전투\s*0곡$/ }));
		for (const title of ["first", "second"]) await fireEvent.change(await main.findByRole("combobox", { name: "곡 추가" }), { target: { value: (await transport.commands.musicLibraryGetV1()).tracks.find(t => t.title === title)!.id } });
		const order = async () => {
			const library = await transport.commands.musicLibraryGetV1();
			return library.playlists[0].trackIds.map(id => library.tracks.find(t => t.id === id)!.title);
		};
		await waitFor(async () => expect(await order()).toEqual(["first", "second"]));
		await fireEvent.click((await main.findAllByRole("button", { name: "아래로" }))[0]);
		await waitFor(async () => expect(await order()).toEqual(["second", "first"]));
	});
});

describe("이야기의 BGM", () => {
	it("마지막 답변이 그대로여도 앞 장면을 편집하면 BGM을 다시 읽는다", async () => {
		const transport = createMockTransport();
		for (const body of ["Earlier <bgm>off</bgm>", "Latest"]) {
			await transport.commands.storyAppendEventV1({ storyId: "story-root", channel: "scene", kind: "assistant", body, actorId: "person-minji", audienceIds: ["person-me", "person-minji"] });
		}
		const { main } = await open("#/story/story-root", transport);
		const earlier = within((await main.findByText(/Earlier/)).closest("article")!);
		await fireEvent.click(earlier.getByRole("button", { name: "편집" }));
		const edit = earlier.getByRole("textbox", { name: "편집" });
		await fireEvent.input(edit, { target: { value: "Edited <bgm>rain</bgm>" } });
		const sync = vi.mocked(players[0].syncStory);
		sync.mockClear();
		await fireEvent.click(earlier.getByRole("button", { name: "저장" }));
		expect(await main.findByText(/Edited/)).toBeInTheDocument();
		await waitFor(() => expect(sync).toHaveBeenCalledWith("story-root", null));
	});

	it("스토리 설정에서 켜고 장면 BGM을 더하면 이야기 메타에 저장된다", async () => {
		const transport = createMockTransport();
		const updated = vi.spyOn(transport.commands, "storyUpdateV1");
		const asked = vi.spyOn(transport.commands, "storyActiveBgmV1");
		await open("#/story/story-root", transport);
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		expect(aside.queryByRole("tab", { name: "음악" })).toBeNull();
		await fireEvent.click(await aside.findByRole("button", { name: "스토리 설정" }));
		const storySettings = within(await screen.findByRole("dialog", { name: "스토리 설정" }));
		await fireEvent.click(await storySettings.findByRole("switch", { name: "이 이야기에서 BGM 자동재생" }));
		await waitFor(() => expect(updated.mock.calls.some(([input]) => JSON.parse(input.metaPatchJson ?? "{}").bgm?.enabled === true)).toBe(true));
		await waitFor(() => expect(asked.mock.calls.length).toBeGreaterThan(1));

		await fireEvent.click(storySettings.getByRole("button", { name: "장면 BGM 추가" }));
		let dialog = within(await screen.findByRole("dialog", { name: "장면 BGM 추가" }));
		await fireEvent.input(dialog.getByRole("textbox", { name: "장면 이름" }), { target: { value: "off" } });
		await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
		expect(await dialog.findByRole("alert")).toHaveTextContent(/off·none·stop/);
		await fireEvent.input(dialog.getByRole("textbox", { name: "장면 이름" }), { target: { value: "전투" } });
		await fireEvent.input(dialog.getByRole("textbox", { name: "분위기 설명" }), { target: { value: "칼이 부딪히는 긴박한 순간" } });
		await fireEvent.input(dialog.getByRole("textbox", { name: "또는 YouTube 링크" }), { target: { value: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" } });
		await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "장면 BGM 추가" })).toBeNull());
		const saved = JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson).bgm;
		expect(saved.cues).toEqual([{ label: "전투", mood: "칼이 부딪히는 긴박한 순간", trackId: null, fallback: { kind: "youtube", videoId: "dQw4w9WgXcQ", startSeconds: null, title: "전투" } }]);
		expect(await storySettings.findByText("칼이 부딪히는 긴박한 순간")).toBeInTheDocument();

		await fireEvent.click(storySettings.getByRole("button", { name: "장면 BGM 추가" }));
		dialog = within(await screen.findByRole("dialog", { name: "장면 BGM 추가" }));
		await fireEvent.input(dialog.getByRole("textbox", { name: "장면 이름" }), { target: { value: " 전투 " } });
		await fireEvent.click(dialog.getByRole("button", { name: "저장" }));
		expect(await dialog.findByRole("alert")).toHaveTextContent("같은 이름의 장면 BGM이 이미 있습니다.");
	});

	it("폴더에서 찾은 기존 곡을 BGM에도 등록하고 앨범 이름과 함께 기본 BGM으로 고른다", async () => {
		const transport = createMockTransport();
		const folder = await transport.commands.musicPickFolderV1(true);
		await transport.commands.musicFolderRescanV1(folder!.id);
		const second = (await transport.commands.musicLibraryGetV1()).tracks.find(t => t.title === "second")!;
		await open("#/story/story-root", transport);
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		await fireEvent.click(await aside.findByRole("button", { name: "스토리 설정" }));
		const storySettings = within(await screen.findByRole("dialog", { name: "스토리 설정" }));
		await fireEvent.click(await storySettings.findByRole("button", { name: "BGM 보관함" }));
		const catalog = within(await screen.findByRole("dialog", { name: "BGM 보관함" }));
		await fireEvent.change(await catalog.findByRole("combobox", { name: "기존 음악을 BGM에도 사용" }), { target: { value: second.id } });
		await waitFor(async () => expect((await transport.commands.musicLibraryGetV1()).tracks.find(t => t.id === second.id)?.purpose).toBe("both"));
		await fireEvent.click(catalog.getByRole("button", { name: "닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "BGM 보관함" })).toBeNull());
		await fireEvent.change(await storySettings.findByRole("combobox", { name: "종류" }), { target: { value: "track" } });
		await fireEvent.click(await storySettings.findByRole("button", { name: /^곡: / }));
		await fireEvent.click(await storySettings.findByRole("option", { name: /^second.*빗소리 모음/ }));
		const { tracks } = await transport.commands.musicLibraryGetV1();
		await waitFor(async () => expect(JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson).bgm.defaultTrackId).toBe(tracks.find(x => x.title === "second")!.id));
	});

	it("BGM 보관함에서 복사한 곡은 개인 음악 보관함에 섞이지 않는다", async () => {
		const transport = createMockTransport();
		const personal = await transport.commands.musicTrackAddLocalV1("C:\\Music\\personal.mp3");
		await transport.commands.musicTrackUpdateV1(personal.id, "personal", "", "", []);
		await open("#/story/story-root", transport);
		const aside = within(await screen.findByRole("complementary", { name: "이야기 정보" }, { timeout: 10000 }));
		await fireEvent.click(await aside.findByRole("button", { name: "스토리 설정" }));
		const storySettings = within(await screen.findByRole("dialog", { name: "스토리 설정" }));
		await fireEvent.click(await storySettings.findByRole("button", { name: "BGM 보관함" }));
		const catalog = within(await screen.findByRole("dialog", { name: "BGM 보관함" }));
		await fireEvent.click(catalog.getByRole("button", { name: "BGM 파일 복사" }));
		expect(await catalog.findByRole("button", { name: "preview-bgm 재생" })).toBeInTheDocument();
		const copy = (await transport.commands.musicLibraryGetV1()).tracks.find(t => t.title === "preview-bgm")!;
		expect(copy).toMatchObject({ purpose: "bgm", source: { kind: "owned_bgm" } });
		await fireEvent.click(catalog.getByRole("button", { name: "닫기" }));
		await fireEvent.change(await storySettings.findByRole("combobox", { name: "종류" }), { target: { value: "track" } });
		await fireEvent.click(await storySettings.findByRole("button", { name: /^곡: / }));
		expect(storySettings.queryByRole("option", { name: "personal" })).toBeNull();
		await fireEvent.click(await storySettings.findByRole("option", { name: "preview-bgm" }));
		await waitFor(async () => expect(JSON.parse((await transport.commands.storyListV1(false)).find(s => s.id === "story-root")!.metaJson).bgm.defaultTrackId).toBe(copy.id));
		await fireEvent.click(storySettings.getByRole("button", { name: "닫기" }));
		await waitFor(() => expect(screen.queryByRole("dialog", { name: "스토리 설정" })).toBeNull());
		await fireEvent.click(await screen.findByRole("button", { name: "설정" }));
		const settings = within(await screen.findByRole("dialog", { name: "설정" }, { timeout: 10000 }));
		await fireEvent.click(within(await settings.findByRole("navigation", { name: "설정 목록" })).getByRole("link", { name: "음악" }));
		expect(await settings.findByRole("heading", { name: "플레이어" })).toBeInTheDocument();
		expect(settings.queryByRole("combobox", { name: "음악 폴더" })).toBeNull();
		await fireEvent.click(await settings.findByRole("button", { name: "곡 관리" }));
		expect(await settings.findByRole("button", { name: "personal 재생" })).toBeInTheDocument();
		expect(settings.queryByRole("button", { name: "preview-bgm 재생" })).toBeNull();
	});

	it("이야기에 들어오면 BGM을 맞추고, 나가면 놓으며, 멈춘 답의 <bgm>은 보이지 않는다", async () => {
		const transport = createMockTransport();
		transport.commands.storyEligiblePartialRepliesV1 = async (storyId, channel) => [{ attemptId: "attempt-1", taskId: "task-gone", requestId: "request-1", storyId, channel, mode: "reply", text: "검이 빛났다.<bgm>전투</bgm> 그리고 정적", targetEventSeq: null, createdAtMs: "1" }];
		const { main } = await open("#/story/story-root", transport);
		const music = players[0];
		await waitFor(() => expect(music.syncStory).toHaveBeenCalledWith("story-root", null));
		const stopped = within(await main.findByRole("group", { name: "응답을 멈췄습니다." }));
		expect(stopped.getByText(/검이 빛났다\./)).toBeInTheDocument();
		expect(stopped.queryByText(/전투/)).toBeNull();
		expect(stopped.queryByText(/bgm/)).toBeNull();
		expect(music.leaveStory).not.toHaveBeenCalled();
		await fireEvent.click(within(screen.getByRole("navigation", { name: "화면" })).getByRole("link", { name: "홈" }));
		await waitFor(() => expect(music.leaveStory).toHaveBeenCalled());
		expect(vi.mocked(music.syncStory).mock.calls.every(([id]) => id === "story-root")).toBe(true);
	});
});

describe("음악 설정", () => {
	it("설정의 음악 탭에서 이 기기의 YouTube 동의와 떠날 때의 동작을 고른다", async () => {
		const { transport } = await open("#/settings");
		await fireEvent.click(within(await screen.findByRole("navigation", { name: "설정 목록" })).getByRole("link", { name: "음악" }));
		expect(await screen.findByRole("heading", { name: "플레이어" })).toBeInTheDocument();
		expect(screen.queryByRole("heading", { name: "이야기 BGM" })).toBeNull();
		expect(screen.getByText(/이 기기에만 저장되고 동기화·기기 연결로 옮겨지지 않습니다/)).toBeInTheDocument();
		await fireEvent.click(screen.getByRole("switch", { name: "이 기기에서 YouTube 임베드 재생 허용" }));
		await fireEvent.change(screen.getByRole("slider", { name: "전환 페이드 시간" }), { target: { value: "1500" } });
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).music.fadeMs).toBe(1500));
		location.hash = "#/settings/chat";
		await fireEvent.change(await screen.findByRole("combobox", { name: "이야기에서 나갈 때" }), { target: { value: "keep" } });
		await waitFor(async () => expect((await transport.commands.appSettingsGetV1()).music).toMatchObject({ allowYoutubeEmbed: true, onLeaveStory: "keep" }));
	});

	it("원격 연결에서는 유틸리티 지시문을 고칠 수 없고, BGM 지시문도 함께 보인다", async () => {
		const base = createMockTransport();
		const transport: TaskTransport = {
			...base,
			remote: true,
			remoteInfo: { mode: "app", hostId: "host", storyDatabaseId: "db-remote", hostDeviceId: "dev-host", hostName: "PC", role: "chat", peerKind: "app", restoreGeneration: "1", visibilityEpoch: "1", viewPort: 1 },
		};
		for (const [tab, group, name] of [["chat", "BGM 프롬프트", "장면 음악 전환 (<bgm>)"], ["chat", "글쓰기 프롬프트", "대필"]]) {
			await open(`#/settings/${tab}`, transport);
			await fireEvent.click(await screen.findByRole("button", { name: `${group} 관리` }));
			if (name === "대필") await fireEvent.click(await screen.findByRole("button", { name: /^대필/ }));
			const dialog = within(await screen.findByRole("dialog", { name }));
			expect(dialog.getByText("원격 연결 중에는 지시문을 호스트 기기에서만 고칠 수 있습니다.")).toBeInTheDocument();
			expect(dialog.getByRole("textbox")).toBeDisabled();
			await fireEvent.click(dialog.getByRole("button", { name: "뒤로" }));
			cleanup();
		}
	});
});
