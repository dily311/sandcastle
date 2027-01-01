import playerScript from "../../src-tauri/src/yt_player.js?raw";
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MusicSettingsV1_Serialize as Settings, MusicYtStateEventV1_Serialize as YtState, StoryActiveBgmResultV1_Serialize as ActiveBgm } from "$/lib/bindings";
import { createRemoteHttpTransport } from "$/lib/ipc/remoteTransport";
import { createMockTransport } from "$/lib/ipc/mockTransport";
import type { TaskTransport } from "$/lib/ipc/transport";
import { toasts } from "$/ui/notices.svelte";
import {
	bgmConfigOf,
	computeEffectiveVolume,
	DEFAULT_MUSIC,
	extractBgmDirectives,
	formatDuration,
	musicStreamUrl,
	normalizeBgmLabel,
	overrideKey,
	parseYoutubeUrl,
	withBgmConfig,
	youtubeWatchUrl,
} from "./music";
import { createMusic, itemOf, type PlayableItem } from "./music.svelte";
import { stripTags } from "./side/moments";
import { createApp } from "./state.svelte";

const VIDEO = "dQw4w9WgXcQ";

class FakeAudio {
	static made: FakeAudio[] = [];
	static playImpl: (audio: FakeAudio) => Promise<void> = async () => {};
	crossOrigin: string | null = null;
	/** What `crossOrigin` was each time `src` was set. */
	crossOriginAtSrc: (string | null)[] = [];
	#src = "";
	volume = 1;
	currentTime = 0;
	duration = Number.NaN;
	paused = true;
	ended = false;
	error: { code: number; message: string } | null = null;
	onplaying: (() => void) | null = null;
	onpause: (() => void) | null = null;
	onwaiting: (() => void) | null = null;
	ontimeupdate: (() => void) | null = null;
	ondurationchange: (() => void) | null = null;
	onended: (() => void) | null = null;
	onerror: (() => void) | null = null;
	canPlayType = vi.fn(() => "");
	play = vi.fn(async () => {
		await FakeAudio.playImpl(this);
		this.paused = false;
		this.onplaying?.();
	});
	pause = vi.fn(() => {
		this.paused = true;
		this.onpause?.();
	});
	constructor(src?: string) {
		if (src) this.#src = src;
		FakeAudio.made.push(this);
	}
	get src() {
		return this.#src;
	}
	set src(value: string) {
		this.crossOriginAtSrc.push(this.crossOrigin);
		this.#src = value;
	}
}

function deferred<T>() {
	let resolve!: (value: T) => void;
	const promise = new Promise<T>(done => (resolve = done));
	return { promise, resolve };
}
const settle = () => new Promise(done => setTimeout(done, 0));

beforeEach(() => {
	FakeAudio.made = [];
	FakeAudio.playImpl = async () => {};
	vi.stubGlobal("Audio", FakeAudio);
	vi.stubGlobal("URL", class extends URL {
		static createObjectURL = () => crypto.randomUUID();
		static revokeObjectURL = () => {};
	});
	toasts.length = 0;
});
afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
	vi.useRealTimers();
});

describe("공통 테스트 벡터 (Rust와 같다)", () => {
	it("YouTube 주소는 엔진과 같은 규칙으로만 받는다", () => {
		expect(parseYoutubeUrl(`https://www.youtube.com/watch?v=${VIDEO}&t=1m30s`)).toEqual({ videoId: VIDEO, startSeconds: 90, url: `https://www.youtube.com/watch?v=${VIDEO}&t=90s` });
		expect(parseYoutubeUrl(`https://youtu.be/${VIDEO}?t=42`)?.startSeconds).toBe(42);
		expect(parseYoutubeUrl(`https://music.youtube.com/watch?v=${VIDEO}`)?.videoId).toBe(VIDEO);
		expect(parseYoutubeUrl(`https://www.youtube.com/shorts/${VIDEO}/`)?.videoId).toBe(VIDEO);
		expect(parseYoutubeUrl(`https://www.youtube-nocookie.com/embed/${VIDEO}?start=86400`)?.startSeconds).toBe(86400);
		expect(parseYoutubeUrl(`https://youtu.be/${VIDEO}?v=${VIDEO}`)?.videoId).toBe(VIDEO);
		for (const bad of [
			`http://www.youtube.com/watch?v=${VIDEO}`,
			`https://evil.com/watch?v=${VIDEO}`,
			`https://youtube.com.evil.com/watch?v=${VIDEO}`,
			`https://user@www.youtube.com/watch?v=${VIDEO}`,
			`https://www.youtube.com:8443/watch?v=${VIDEO}`,
			`https://www.youtube.com/watch?v=${VIDEO}&v=aaaaaaaaaaa`,
			`https://www.youtube.com/watch?v=short`,
			`https://www.youtube.com/watch?v=${VIDEO}&t=86401`,
			`https://www.youtube.com/watch?v=${VIDEO}&t=1x`,
			`https://www.youtube.com/watch?v=${VIDEO}&t=10&start=11`,
			`https://www.youtube.com/playlist?list=x`,
			`https://youtu.be/a/${VIDEO}`,
			` https://youtu.be/${VIDEO}`,
			`https://www.%79outube.com/watch?v=${VIDEO}`,
			"not a url",
		]) {
			expect(parseYoutubeUrl(bad), bad).toBeNull();
		}
		expect(youtubeWatchUrl(VIDEO)).toBe(`https://www.youtube.com/watch?v=${VIDEO}`);
		expect(() => youtubeWatchUrl("x")).toThrow();
	});

	it("장면 이름은 접고 줄이고 길이를 잰다", () => {
		expect(normalizeBgmLabel("  Rainy   Night\t")).toBe("rainy night");
		expect(normalizeBgmLabel("비 오는 밤")).toBe("비 오는 밤");
		expect(normalizeBgmLabel("가".repeat(48))).toBe("가".repeat(48));
		expect(normalizeBgmLabel("가".repeat(49))).toBeNull();
		for (const bad of ["", "   ", ".", "..", " . ", "a/b", "a\\b", "c:x", "<x", "x>", "a\u0000b", "a\u0007b"]) expect(normalizeBgmLabel(bad), JSON.stringify(bad)).toBeNull();
	});

	it("완성된 태그만 순서대로 읽고 다른 숨은 태그 안은 건너뛴다", () => {
		const body = "비가 왔다. <bgm>Rainy  Night</bgm> 그리고 <BGM >off</bgm > 끝 <bgm>a/b</bgm><bgm>STOP</bgm><bgm>none</bgm><bgm/><bgm>  calm </bgm>";
		expect(extractBgmDirectives(body)).toEqual([{ kind: "play", label: "Rainy Night" }, { kind: "stop" }, { kind: "stop" }, { kind: "stop" }, { kind: "play", label: "calm" }]);
		expect(extractBgmDirectives(`<bgm>${"x".repeat(257)}</bgm>`)).toEqual([]);
		expect(extractBgmDirectives(`<bgm>${" ".repeat(252)}calm</bgm>`)).toEqual([{ kind: "play", label: "calm" }]);
		expect(extractBgmDirectives(`<bgm>${"가".repeat(48)}</bgm>`)).toEqual([{ kind: "play", label: "가".repeat(48) }]);
		expect(extractBgmDirectives(`<bgm>${"가".repeat(86)}</bgm>`)).toEqual([]);
		expect(extractBgmDirectives("<bgm>unclosed")).toEqual([]);
		expect(extractBgmDirectives("<bgmx>a</bgmx>")).toEqual([]);
		expect(extractBgmDirectives("<note>x <bgm>rain</bgm></note>")).toEqual([]);
		expect(extractBgmDirectives("<note>x</note> <bgm>rain</bgm>")).toEqual([{ kind: "play", label: "rain" }]);
	});

	it("확정된 글은 완성된 태그만 지우고, 홀로 남은 <bgm> 뒤의 글은 삼키지 않는다", () => {
		expect(stripTags("비가 왔다. <bgm>rain</bgm>")).toBe("비가 왔다.");
		expect(stripTags('a <bgm>rain</bgm> b <bgm src="x" /> c')).toBe("a b c");
		expect(stripTags("<bgm>off</bgm>")).toBe("");
		expect(stripTags("<bgm>rain</bgm>\n\n비가 온다.")).toBe("\n\n비가 온다.");
		for (const kept of ["그는 <bgm> 태그를 말했다. 그리고 이야기는 계속된다.", "말 <bgm", "말 <bg", "<bgmx>a</bgmx>"]) expect(stripTags(kept)).toBe(kept);
		const long = `앞 <bgm>${"x".repeat(257)}</bgm> 뒤`;
		expect(stripTags(long)).toBe(long);
		const stray = `앞 <bgm>${"x".repeat(300)} 뒤의 이야기`;
		expect(stripTags(stray)).toBe(stray);
		expect(stripTags(`앞 <bgm>${"가".repeat(48)}</bgm> 뒤`)).toBe("앞 뒤");
		const tooManyBytes = `앞 <bgm>${"가".repeat(86)}</bgm> 뒤`;
		expect(stripTags(tooManyBytes)).toBe(tooManyBytes);
		expect(stripTags("말 <note>비밀</note> <bgm>rain</bgm>")).toBe("말");
	});

	it("흐르는 중에는 끝에 오는 미완성 꼬리만 잠시 숨긴다", () => {
		for (const partial of ["말 <", "말 <b", "말 <bg", "말 <bgm", "말 <bgm>", "말 <bgm>비 오는", "말 <bgm>rain</bg", "말 <bgm>rain</bgm", '말 <bgm src="x"']) {
			expect(stripTags(partial, true), partial).toBe("말");
		}
		expect(stripTags("말 <bgm>rain</bgm>", true)).toBe("말");
		const goneTooFar = `말 <bgm>${"x".repeat(276)}`;
		expect(stripTags(goneTooFar, true)).toBe(goneTooFar);
		expect(stripTags("말 <bgm>비 오는", false)).toBe("말 <bgm>비 오는");
	});

	it("이야기 설정은 엔진이 받을 모양만 읽고 쓴다", () => {
		const track = crypto.randomUUID();
		const list = crypto.randomUUID();
		const meta = JSON.stringify({ title: "x", bgm: { enabled: true, autoSwitch: true, defaultTrackId: track, cues: [{ label: "Rain", mood: "slow" }] } });
		expect(bgmConfigOf({ metaJson: meta })).toMatchObject({ enabled: true, defaultTrackId: track, cues: [{ label: "Rain", mood: "slow", trackId: null, fallback: null }] });
		expect(bgmConfigOf({ metaJson: JSON.stringify({ bgm: { enabled: "yes" } }) }).enabled).toBe(false);
		expect(withBgmConfig(meta, { defaultPlaylistId: list }).bgm).toMatchObject({ defaultTrackId: null, defaultPlaylistId: list });
		expect(withBgmConfig(meta, { defaultTrackId: track }).bgm).toMatchObject({ defaultTrackId: track, defaultPlaylistId: null });
		for (const bad of [
			{ cues: [{ label: "off", mood: "", trackId: null, fallback: null }] },
			{ cues: [{ label: "a", mood: "", trackId: null, fallback: null }, { label: " A ", mood: "", trackId: null, fallback: null }] },
			{ cues: [{ label: "a", mood: "C:\\Music\\a.mp3", trackId: null, fallback: null }] },
			{ defaultFallback: { kind: "youtube" as const, videoId: VIDEO, startSeconds: 86401, title: "x" } },
			{ defaultFallback: { kind: "local" as const, fileName: "../a.mp3", title: "x" } },
			{ defaultFallback: { kind: "local" as const, fileName: "a.mp3", title: "/storage/emulated/0/a" } },
			{ defaultTrackId: "not-a-uuid" },
		]) {
			expect(() => withBgmConfig(meta, bad), JSON.stringify(bad)).toThrow();
		}
	});

	it("소리 크기·주소·키·시간을 한 곳에서 계산한다", () => {
		const base = { baseVolume: 60, muted: false, disguised: false, fadeFactor: 1, ducking: false, duckPercent: 20 };
		expect(computeEffectiveVolume(base)).toBeCloseTo(0.6);
		expect(computeEffectiveVolume({ ...base, ducking: true })).toBeCloseTo(0.12);
		expect(computeEffectiveVolume({ ...base, fadeFactor: 0.5 })).toBeCloseTo(0.3);
		expect(computeEffectiveVolume({ ...base, muted: true })).toBe(0);
		expect(computeEffectiveVolume({ ...base, disguised: true })).toBe(0);
		expect(musicStreamUrl("abc", "windows")).toBe("http://music.localhost/t/abc");
		expect(musicStreamUrl("abc", "android")).toBe("http://music.localhost/t/abc");
		expect(musicStreamUrl("abc", "mac")).toBe("music://localhost/t/abc");
		expect(overrideKey("db", "s")).toBe("db\u001fs");
		expect(overrideKey("db", "s", "rain storm")).toBe("db\u001fs\u001frain storm");
		expect(formatDuration(5)).toBe("0:05");
		expect(formatDuration(3725)).toBe("1:02:05");
	});
});

type Options = { platform?: "windows" | "android"; settings?: Partial<Settings>; transport?: TaskTransport };
function setup({ platform = "windows", settings = {}, transport }: Options = {}) {
	const mock = createMockTransport();
	const yt = new Set<(event: { payload: YtState }) => void>();
	const base: TaskTransport = transport ?? { ...mock, events: { ...mock.events, musicYtState: { listen: async cb => (yt.add(cb as never), () => void yt.delete(cb as never)) } } };
	const state = { settings: { ...DEFAULT_MUSIC, fadeMs: 0, ...settings } as Settings, disguised: false, audible: false, epoch: 0 };
	if (!transport) void mock.commands.appSettingsSetV1({ music: state.settings });
	const databaseId = vi.fn(async () => "db-1");
	const music = createMusic({
		transport: base,
		settings: () => state.settings,
		disguised: () => state.disguised,
		audible: () => state.audible,
		fence: () => ({ expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" }),
		personaEpoch: () => state.epoch,
		databaseId,
		platform,
	});
	const emitYt = (payload: Partial<YtState> & { playGen: number }) => {
		for (const cb of yt) cb({ payload: { ready: true, state: -1, currentTime: 0, duration: 0, errorCode: null, autoplayBlocked: false, ...payload } });
	};
	return { music, commands: base.commands, state, emitYt, databaseId };
}
async function addTracks({ commands, music }: { commands: TaskTransport["commands"]; music: { refresh(): Promise<void> } }, ...names: string[]) {
	const made = [];
	for (const name of names) made.push(await commands.musicTrackAddLocalV1(`C:\\Music\\${name}`));
	await music.refresh();
	return made;
}
const bgm = (over: Partial<ActiveBgm> = {}): ActiveBgm => ({
	kind: "default", label: null, normalizedLabel: null, trackId: null, playlistId: null, fallback: null,
	lastSceneUid: "u1", lastSceneRev: "1", visibilityEpoch: "1", restoreGeneration: "1", anchorMatched: true, bgmContextFingerprint: `${over.lastSceneUid ?? "u1"}:${over.lastSceneRev ?? "1"}`, ...over,
});
const playingAudio = () => FakeAudio.made.filter(a => !a.paused);


describe("재생목록 끝", () => {
	it("마지막 곡이 끝나면 큐를 보존하고 다시 재생할 때 그 목록만 처음부터 틀며 직접 정지는 비운다", async () => {
		const { music, commands } = setup();
		const [a, b] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "outside.mp3");
		const list = (await music.upsertPlaylist(null, "list", [a.id, b.id]))!;
		await music.playPlaylist(list.id);
		const first = FakeAudio.made[0];
		first.onended?.();
		await vi.waitFor(() => expect(music.current?.key).toBe(`track:${b.id}`));
		await vi.waitFor(() => expect(music.playing).toBe(true));
		const last = FakeAudio.made[1];
		last.onended?.();
		await vi.waitFor(() => expect(music.current).toBeNull());
		expect(music.queue.map(item => item.key)).toEqual([`track:${a.id}`, `track:${b.id}`]);
		expect(music.queueIndex).toBe(-1);
		expect(music.statusKind).toBe("idle");
		expect(playingAudio()).toHaveLength(0);
		expect(FakeAudio.made).toHaveLength(2);
		music.toggle();
		await vi.waitFor(() => expect(music.current?.key).toBe(`track:${a.id}`));
		await vi.waitFor(() => expect(music.playing).toBe(true));
		expect(music.queue.map(item => item.key)).toEqual([`track:${a.id}`, `track:${b.id}`]);
		await music.stop();
		expect(music.queue).toEqual([]);
		expect(music.current).toBeNull();
		music.destroy();
	});
});

describe("StoryBgmDirector", () => {
	it("수동 재생이 끝나거나 정지되면 최신 장면 BGM을 다시 틀고 수동 목록은 보존한다", async () => {
		const { music, commands } = setup();
		const [a, b, old, next] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "old.mp3", "next.mp3");
		const list = (await music.upsertPlaylist(null, "mine", [a.id, b.id]))!;
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: old.id }));
		await music.syncStory("s");
		await music.playPlaylist(list.id);
		music.pause();
		active.mockResolvedValue(bgm({ kind: "cue", label: "Next", normalizedLabel: "next", trackId: next.id, lastSceneUid: "u2" }));
		await music.syncStory("s");
		expect(music.current?.title).toBe("a");
		expect(music.paused).toBe(true);
		music.resume();
		await vi.waitFor(() => expect(music.playing).toBe(true));
		FakeAudio.made.at(-1)!.onended?.();
		await vi.waitFor(() => expect(music.current?.title).toBe("b"));
		await vi.waitFor(() => expect(music.playing).toBe(true));
		FakeAudio.made.at(-1)!.onended?.();
		await vi.waitFor(() => expect(music.current?.title).toBe("next"));
		expect(playingAudio()).toHaveLength(1);
		expect(music.manualQueue.map(item => item.title)).toEqual(["a", "b"]);
		music.toggleManual();
		await vi.waitFor(() => expect(music.current?.title).toBe("a"));
		await music.stop();
		await vi.waitFor(() => expect(music.current?.title).toBe("next"));
		expect(music.manualQueue.map(item => item.title)).toEqual(["a", "b"]);
		music.destroy();
	});

	it("BGM 미리듣기는 최근 수동 음악을 바꾸지 않고 수동 재생을 가로채지 않는다", async () => {
		const { music, commands } = setup();
		const [a, b] = await addTracks({ commands, music }, "manual.mp3", "preview.mp3");
		await music.previewTrack(b.id);
		expect(music.current?.title).toBe("preview");
		expect(music.recent).toEqual([]);
		await music.playTrack(a.id);
		await music.previewTrack(b.id);
		expect(music.current?.title).toBe("manual");
		expect(music.recent.map(item => item.title)).toEqual(["manual"]);
		music.destroy();
	});


	it("수동 곡을 재생한 채 다른 이야기로 이동하면 그 이야기의 BGM이 정지 후 시작한다", async () => {
		const { music, commands } = setup();
		const [mine, a, b] = await addTracks({ commands, music }, "mine.mp3", "a.mp3", "b.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		await music.playTrack(mine.id);
		music.leaveStory();
		music.enterStory("s2");
		active.mockResolvedValue(bgm({ trackId: b.id }));
		await music.syncStory("s2");
		expect(music.current?.title).toBe("mine");
		expect(music.playing).toBe(true);
		await music.stop();
		expect(music.current?.title).toBe("b");
		expect(music.manualQueue.map(item => item.title)).toEqual(["mine"]);
		music.destroy();
	});

	it("수동 정지 후 늦게 돌아온 BGM 조회는 새 수동 곡을 가로채지 않는다", async () => {
		const { music, commands } = setup();
		const [a, b, story] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "story.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: story.id }));
		await music.syncStory("s");
		await music.playTrack(a.id);
		const answer = deferred<ActiveBgm>();
		active.mockReturnValueOnce(answer.promise);
		const stopping = music.stop();
		await vi.waitFor(() => expect(active).toHaveBeenCalledTimes(2));
		await music.playTrack(b.id);
		answer.resolve(bgm({ trackId: story.id }));
		await stopping;
		expect(music.current?.title).toBe("b");
		expect(playingAudio()).toHaveLength(1);
		music.destroy();
	});

	it("직접 고른 재생목록은 같은 이야기의 장면 전환으로 중단되지 않는다", async () => {
		const { music, commands } = setup();
		const [a, b, c] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "bgm.mp3");
		const list = (await music.upsertPlaylist(null, "list", [a.id, b.id]))!;
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: c.id }));
		await music.syncStory("s");
		await music.playPlaylist(list.id);
		active.mockResolvedValue(bgm({ trackId: c.id, lastSceneUid: "u2" }));
		await music.syncStory("s");
		expect(music.current?.title).toBe("a");
		expect(music.queue.map(item => item.title)).toEqual(["a", "b"]);
		FakeAudio.made.at(-1)!.onended?.();
		await vi.waitFor(() => expect(music.current?.title).toBe("b"));
		music.destroy();
	});

	it("재생에 성공한 수동 곡만 최근 순서로 남고, 같은 곡은 중복되지 않는다", async () => {
		const { music, commands } = setup();
		const [a, b, failed] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "failed.mp3");
		await music.playTrack(a.id);
		await music.playTrack(b.id);
		await music.playTrack(a.id);
		vi.spyOn(commands, "musicStreamTokenV1").mockRejectedValueOnce(new Error("failed"));
		await music.playTrack(failed.id);
		expect(music.recent.map(item => item.title)).toEqual(["a", "b"]);
		music.onTurnOver();
		expect(music.recent).toEqual([]);
		music.destroy();
	});

	it.each(["leaveStory", "onTurnOver", "pause"] as const)("토큰을 기다리다가 %s 하면 늦은 토큰은 폐기한다", async cancel => {
		const { music, commands } = setup();
		const [track] = await addTracks({ commands, music }, "rain.mp3");
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: track.id }));
		const token = deferred<string>();
		const issue = vi.spyOn(commands, "musicStreamTokenV1").mockReturnValueOnce(token.promise);
		const revoke = vi.spyOn(commands, "musicStreamTokenRevokeV1");
		const syncing = music.syncStory("s");
		await vi.waitFor(() => expect(issue).toHaveBeenCalled());
		music[cancel]();
		token.resolve("a".repeat(64));
		await syncing;
		expect(FakeAudio.made[0].play).not.toHaveBeenCalled();
		expect(revoke).toHaveBeenCalledWith("a".repeat(64));
		expect(music.buffering).toBe(false);
		expect(music.playing).toBe(false);
		if (cancel === "onTurnOver") expect(music.queue).toEqual([]);
		music.destroy();
	});

	it.each(["story", "library", "database"])("%s 응답을 기다리며 직접 고른 곡을 유지한다", async phase => {
		const { music, commands, databaseId } = setup();
		const a = await commands.musicTrackAddLocalV1("C:\\Music\\story.mp3");
		const b = await commands.musicTrackAddLocalV1("C:\\Music\\manual.mp3");
		if (phase !== "library") await music.refresh();
		const data = await commands.musicLibraryGetV1();
		const gate = deferred<void>();
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		const read = vi.spyOn(commands, "musicLibraryGetV1");
		if (phase === "story") active.mockReturnValueOnce(gate.promise.then(() => bgm({ trackId: a.id })));
		if (phase === "library") read.mockReturnValueOnce(gate.promise.then(() => data));
		if (phase === "database") databaseId.mockReturnValueOnce(gate.promise.then(() => "db-1"));
		const syncing = music.syncStory("s");
		await vi.waitFor(() => expect({ story: active, library: read, database: databaseId }[phase]).toHaveBeenCalled());
		if (phase === "library") await music.playItem(itemOf(b));
		else await music.playTrack(b.id);
		gate.resolve();
		await syncing;
		expect(music.current?.title).toBe("manual");
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		active.mockResolvedValue(bgm({ trackId: a.id, lastSceneRev: "2" }));
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		await music.stop();
		expect(music.current?.title).toBe("story");
		music.destroy();
	});

	it("첫 동기화 도중 직접 고른 곡은 다른 장면에서도 정지할 때까지 유지한다", async () => {
		const { music, commands } = setup();
		const [track] = await addTracks({ commands, music }, "manual.mp3");
		const first = deferred<ActiveBgm>();
		vi.spyOn(commands, "storyActiveBgmV1").mockReturnValueOnce(first.promise).mockResolvedValue(bgm({ kind: "stop", lastSceneUid: "u2" }));
		const syncing = music.syncStory("s");
		await music.playTrack(track.id);
		first.resolve(bgm({ kind: "stop" }));
		await syncing;
		expect(music.playing).toBe(true);
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		await music.stop();
		expect(music.current).toBeNull();
		music.destroy();
	});

	it("첫 동기화 호출 전에 이야기를 연 상태에서 직접 고른 곡도 첫 장면을 유지한다", async () => {
		const { music, commands } = setup();
		const a = await commands.musicTrackAddLocalV1("C:\\Music\\story.mp3");
		const b = await commands.musicTrackAddLocalV1("C:\\Music\\manual.mp3");
		await music.refresh();
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		music.enterStory("s");
		await music.playTrack(b.id);
		expect(music.current?.title).toBe("manual");
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		active.mockResolvedValue(bgm({ trackId: a.id, lastSceneRev: "2" }));
		await music.syncStory("s");
		expect(music.current?.title).toBe("manual");
		await music.stop();
		expect(music.current?.title).toBe("story");
		music.destroy();
	});

	it("새 장면의 Stop을 기다리는 중에 자동 반복해도 멈춘다", async () => {
		const { music, commands } = setup();
		const [track] = await addTracks({ commands, music }, "story.mp3");
		const stop = deferred<ActiveBgm>();
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValueOnce(bgm({ trackId: track.id })).mockReturnValueOnce(stop.promise);
		await music.syncStory("s");
		const syncing = music.syncStory("s");
		FakeAudio.made[0].onended?.();
		await settle();
		expect(FakeAudio.made).toHaveLength(2);
		stop.resolve(bgm({ kind: "stop", lastSceneUid: "u2" }));
		await syncing;
		expect(music.current).toBeNull();
		expect(playingAudio()).toHaveLength(0);
		music.destroy();
	});

	it("직접 멈춘 곡은 장면이 바뀌어도 같은 곡이면 멈춰 있고 사용자 전환은 즉시 비운다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "rain.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s");
		music.pause();
		active.mockResolvedValue(bgm({ trackId: a.id, kind: "cue", label: "Rain", normalizedLabel: "rain", lastSceneRev: "2" }));
		await music.syncStory("s");
		expect(music.paused).toBe(true);
		music.resume();
		await settle();
		expect(music.playing).toBe(true);
		music.onTurnOver();
		expect(playingAudio()).toEqual([]);
		expect(music.queue).toEqual([]);
		expect(music.activeStoryCue).toBeNull();
		music.destroy();
	});

	it("페이드 중 일시정지한 오디오는 이전 전환이 해제하지 않는다", async () => {
		const { music, commands, state } = setup();
		const [a, b] = await addTracks({ commands, music }, "a.mp3", "b.mp3");
		await music.playTrack(a.id);
		state.settings.fadeMs = 30;
		const switching = music.playTrack(b.id);
		music.pause();
		music.resume();
		await switching;
		await vi.waitFor(() => expect(music.playing).toBe(true));
		expect(playingAudio()).toEqual([FakeAudio.made[0]]);
		expect(FakeAudio.made).toHaveLength(1);
		music.destroy();
	});

	it("브리지 주소나 스트림 발급 중 위장 모드로 바뀌면 재생을 시작하지 않는다", async () => {
		const { music, commands, state } = setup({ settings: { allowYoutubeEmbed: true } });
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		const [a] = await addTracks({ commands, music }, "theme.mp3");
		const local = music.playTrack(a.id);
		state.disguised = true;
		await local;
		expect(FakeAudio.made[0].play).not.toHaveBeenCalled();
		state.disguised = false;
		const bridge = music.playTrack(yt.id);
		state.disguised = true;
		await bridge;
		expect(music.ytDockOpen).toBe(false);
		expect(music.ytBridgeInfo).toBeNull();
		music.destroy();
	});

	it("위장 중에는 직접 재생하거나 재개해도 오디오와 도크가 열리지 않는다", async () => {
		const { music, commands, state } = setup({ settings: { allowYoutubeEmbed: true } });
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const list = await music.upsertPlaylist(null, "list", [a.id, yt.id]);
		state.disguised = true;
		await music.playTrack(a.id);
		await music.playTrack(yt.id);
		await music.playPlaylist(list!.id);
		music.resume();
		music.toggle();
		expect(music.current).toBeNull();
		expect(music.ytDockOpen).toBe(false);
		expect(FakeAudio.made).toHaveLength(0);
		music.destroy();
	});

	it("재생목록에서 사라진 곡 뒤의 선택은 ID로 찾는다", async () => {
		const { music, commands } = setup();
		const [a, b, c] = await addTracks({ commands, music }, "a.mp3", "b.mp3", "c.mp3");
		const list = await music.upsertPlaylist(null, "list", [a.id, b.id, c.id]);
		const data = await commands.musicLibraryGetV1();
		data.tracks.find(track => track.id === a.id)!.available = false;
		vi.spyOn(commands, "musicLibraryGetV1").mockResolvedValue(data);
		await music.refresh();
		await music.playPlaylist(list!.id, b.id);
		expect(music.current?.title).toBe("b");
		expect(music.queueIndex).toBe(0);
		await music.playPlaylist(list!.id, a.id);
		expect(music.current?.title).toBe("b");
		music.destroy();
	});

	it("기본곡을 이 기기 주소로 재생하고 crossOrigin을 src보다 먼저 둔다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "theme.mp3");
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("theme");
		expect(music.statusKind).toBe("playing");
		expect(music.origin).toBe("story");
		const [audio] = FakeAudio.made;
		expect(audio.src).toMatch(/^http:\/\/music\.localhost\/t\/[0-9a-f]{64}$/);
		expect(audio.crossOriginAtSrc).toEqual(["anonymous"]);
		expect(audio.volume).toBeCloseTo(0.6);
		music.destroy();
	});

	it("기본 재생목록은 가용 곡을 큐로 싣고, 끝나면 다음 곡으로, 마지막 뒤에는 처음으로 돈다", async () => {
		const { music, commands } = setup();
		const [a, b] = await addTracks({ commands, music }, "a.mp3", "b.mp3");
		const list = (await music.upsertPlaylist(null, "밤", [a.id, b.id]))!;
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ playlistId: list.id }));
		await music.syncStory("s1");
		expect(music.queue.map(x => x.title)).toEqual(["a", "b"]);
		expect(music.current?.title).toBe("a");
		FakeAudio.made[0].onended?.();
		await vi.waitFor(() => expect(music.current?.title).toBe("b"));
		FakeAudio.made[1].onended?.();
		await vi.waitFor(() => expect(music.current?.title).toBe("a"));
		await music.syncStory("s1");
		expect(FakeAudio.made).toHaveLength(3);
		music.destroy();
	});

	it("AI 큐가 오면 그 곡으로 바꾸고, 같은 큐가 다시 와도 다시 시작하지 않는다", async () => {
		const { music, commands } = setup();
		const [a, b] = await addTracks({ commands, music }, "a.mp3", "rain.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		active.mockResolvedValue(bgm({ kind: "cue", label: "Rain", normalizedLabel: "rain", trackId: b.id, lastSceneUid: "u2" }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("rain");
		expect(music.activeStoryCue).toBe("Rain");
		const gen = music.switchGen;
		active.mockResolvedValue(bgm({ kind: "cue", label: "Rain", normalizedLabel: "rain", trackId: b.id, lastSceneUid: "u3" }));
		await music.syncStory("s1");
		expect(music.switchGen).toBe(gen);
		expect(playingAudio()).toHaveLength(1);
		music.destroy();
	});

	it("손으로 고른 곡은 스와이프로 rev가 바뀌어도 남고 정지하면 최신 이야기 곡으로 돌아간다", async () => {
		const { music, commands } = setup();
		const [a, b, c] = await addTracks({ commands, music }, "a.mp3", "mine.mp3", "cue.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		await music.playTrack(b.id);
		expect(music.origin).toBe("manual");
		active.mockResolvedValue(bgm({ kind: "cue", label: "x", normalizedLabel: "x", trackId: c.id }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("mine");
		active.mockResolvedValue(bgm({ kind: "cue", label: "x", normalizedLabel: "x", trackId: c.id, lastSceneRev: "2" }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("mine");
		await music.stop();
		expect(music.current?.title).toBe("cue");
		expect(music.origin).toBe("story");
		music.destroy();
	});

	it("Stop이면 조용히 멈추고 다시 물어도 조용하다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		active.mockResolvedValue(bgm({ kind: "stop", lastSceneUid: "u2" }));
		await music.syncStory("s1");
		expect(music.current).toBeNull();
		expect(music.statusKind).toBe("idle");
		expect(FakeAudio.made[0].paused).toBe(true);
		const gen = music.switchGen;
		await music.syncStory("s1");
		expect(music.switchGen).toBe(gen);
		expect(playingAudio()).toHaveLength(0);
		music.destroy();
	});

	it("이 기기의 재연결은 storyDatabaseId 범위 안에서만 쓴다", async () => {
		const { music, commands } = setup();
		const [a, b, c, d] = await addTracks({ commands, music }, "story.mp3", "mine.mp3", "cue.mp3", "other.mp3");
		await music.setDefaultOverride("db-2", "s1", d.id);
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("story");
		await music.setDefaultOverride("db-1", "s1", b.id);
		await music.syncStory("s1");
		expect(music.current?.title).toBe("mine");
		await music.setCueOverride("db-1", "s1", " RAIN ", c.id);
		active.mockResolvedValue(bgm({ kind: "cue", label: "Rain", normalizedLabel: "rain", trackId: a.id }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("cue");
		music.destroy();
	});

	it("장면 곡이 이 기기에 없으면 같은 파일 이름의 곡으로, 그것도 없으면 file_missing을 알린다", async () => {
		const { music, commands } = setup();
		await addTracks({ commands, music }, "Rain.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: crypto.randomUUID(), fallback: { kind: "local", fileName: "rain.mp3", title: "비" } }));
		await music.syncStory("s1");
		expect(music.current?.title).toBe("Rain");
		active.mockResolvedValue(bgm({ kind: "cue", label: "x", normalizedLabel: "x", fallback: { kind: "local", fileName: "gone.mp3", title: "없는 곡" } }));
		await music.syncStory("s1");
		expect(music.statusKind).toBe("file_missing");
		expect(music.errorMessage).toBe("없는 곡");
		music.destroy();
	});

	it("autoplayInStory가 꺼져 있거나 위장 중이면 아무것도 틀지 않는다", async () => {
		for (const turn of ["autoplay", "disguise"] as const) {
			const { music, commands, state } = setup({ settings: { autoplayInStory: turn !== "autoplay" } });
			state.disguised = turn === "disguise";
			const [a] = await addTracks({ commands, music }, "a.mp3");
			const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
			await music.syncStory("s1");
			expect(active).toHaveBeenCalled();
			expect(music.current).toBeNull();
			expect(FakeAudio.made).toHaveLength(0);
			music.destroy();
		}
	});

	it("위장 모드가 켜지면 바로 멈추고 YouTube도 닫는다", async () => {
		const { music, commands } = setup({ platform: "android", settings: { allowYoutubeEmbed: true } });
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const revoke = vi.spyOn(commands, "musicStreamTokenRevokeV1");
		await music.playTrack(a.id);
		music.onDisguise(true);
		expect(FakeAudio.made[0].pause).toHaveBeenCalled();
		expect(revoke).toHaveBeenCalledTimes(1);
		expect(music.current).toBeNull();
		const close = vi.spyOn(commands, "musicYtCloseV1");
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		await music.refresh();
		await music.playTrack(yt.id);
		music.onDisguise(true);
		expect(close).toHaveBeenCalledWith(null);
		music.destroy();
	});

	it("turnOver 뒤에 온 이전 답은 쓰지 않는다", async () => {
		const { music, commands, state } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const late = deferred<ActiveBgm>();
		vi.spyOn(commands, "storyActiveBgmV1").mockReturnValue(late.promise);
		const syncing = music.syncStory("s1");
		music.onTurnOver();
		state.epoch++;
		late.resolve(bgm({ trackId: a.id }));
		await syncing;
		expect(music.current).toBeNull();
		expect(FakeAudio.made).toHaveLength(0);
		music.destroy();
	});

	it("이야기를 떠나면 이야기가 튼 곡만 멈추고, 사람이 튼 곡은 그대로 둔다", async () => {
		const { music, commands } = setup();
		const [a, b] = await addTracks({ commands, music }, "a.mp3", "b.mp3");
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		music.leaveStory();
		await vi.waitFor(() => expect(music.statusKind).toBe("paused"));
		expect(FakeAudio.made[0].paused).toBe(true);
		await music.syncStory("s1");
		expect(music.statusKind).toBe("playing");
		expect(FakeAudio.made).toHaveLength(1);
		await music.playTrack(b.id);
		music.leaveStory();
		await settle();
		expect(music.statusKind).toBe("playing");
		music.destroy();
	});

	it("destroy는 모든 재생과 토큰·대기 중인 동기화를 정리한다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const active = vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: a.id }));
		await music.syncStory("s1");
		const revoke = vi.spyOn(commands, "musicStreamTokenRevokeV1");
		const late = deferred<ActiveBgm>();
		active.mockReturnValue(late.promise);
		const syncing = music.syncStory("s1");
		music.destroy();
		late.resolve(bgm({ trackId: a.id, lastSceneRev: "9" }));
		await syncing;
		expect(FakeAudio.made[0].paused).toBe(true);
		expect(revoke).toHaveBeenCalledTimes(1);
		expect(FakeAudio.made).toHaveLength(1);
	});

	it("목 엔진은 현재 이야기의 공개 범위와 복원 세대를 검사한다", async () => {
		const { commands, music } = setup();
		const { id } = await commands.storyCreateV1({ title: "비", personaId: null, clockDriver: "manual", initialClockAtMs: "0", metaJson: "{}" });
		const page = vi.spyOn(commands, "storyTimelinePageV1");
		for (const [epoch, restore] of [["0", "1"], ["1", "0"]]) {
			await expect(commands.storyActiveBgmV1({ storyId: id, gameEnabled: false, expectedVisibilityEpoch: epoch, expectedRestoreGeneration: restore })).rejects.toMatchObject({ code: "STALE_VISIBILITY_EPOCH" });
		}
		expect(page).not.toHaveBeenCalled();
		const stories = await commands.storyListV1(false);
		vi.spyOn(commands, "storyListV1").mockResolvedValue(stories.map(story => ({ ...story, visibilityEpoch: "4", restoreGeneration: "7" })));
		await expect(commands.storyActiveBgmV1({ storyId: id, gameEnabled: false, expectedVisibilityEpoch: "1", expectedRestoreGeneration: "1" })).rejects.toMatchObject({ code: "STALE_VISIBILITY_EPOCH" });
		await expect(commands.storyActiveBgmV1({ storyId: id, gameEnabled: false })).resolves.toMatchObject({ visibilityEpoch: "4", restoreGeneration: "7" });
		music.destroy();
	});

	it("목 엔진은 직접 쓴 초안을 제외하고 1만 건 전의 지시도 찾는다", async () => {
		const { commands, music } = setup();
		const metaJson = JSON.stringify({ bgm: { enabled: true, autoSwitch: true, cues: [] } });
		const story = await commands.storyCreateV1({ title: "비", personaId: null, clockDriver: "manual", initialClockAtMs: "0", metaJson });
		const event = await commands.storyAppendEventV1({ storyId: story.id, channel: "scene", kind: "assistant", body: "words", audienceIds: [] });
		const template = await commands.storyTimelinePageV1({ storyId: story.id });
		const events = Array.from({ length: 10002 }, (_, i) => ({
			...event, seq: String(i + 1), uid: "e" + i, body: i === 0 || i === 10001 ? "words <bgm>off</bgm>" : "words",
			metaJson: i === 10001 ? '{"literalDraft":true}' : "{}",
		}));
		// The preview resolves lineage before slicing each requested page.
		const { createMusicMockHandlers } = await import("$/lib/ipc/musicMock");
		const mock = createMusicMockHandlers(() => ({ ...commands, storyTimelinePageV1: async ({ beforeSeq, limit }) => {
			const end = beforeSeq ? Number(beforeSeq) - 1 : events.length;
			const start = Math.max(0, end - (limit ?? 50));
			return { ...template, events: events.slice(start, end), hasMore: start > 0, nextBeforeSeq: events[start].seq };
		} }));
		expect(await mock.storyActiveBgmV1({ storyId: story.id, gameEnabled: false })).toMatchObject({ kind: "stop", lastSceneUid: "e10000" });
		music.destroy();
	});

	it("목 엔진의 story_active_bgm_v1이 마지막 장면의 <bgm>을 끝까지 따라간다", async () => {
		const { music, commands } = setup();
		const [a, rain] = await addTracks({ commands, music }, "a.mp3", "rain.mp3");
		const metaJson = JSON.stringify({ bgm: { enabled: true, autoSwitch: true, defaultTrackId: a.id, cues: [{ label: "Rain", mood: "slow", trackId: rain.id }] } });
		const story = await commands.storyCreateV1({ title: "비", personaId: null, clockDriver: "manual", initialClockAtMs: "0", metaJson });
		await music.syncStory(story.id);
		expect(music.current?.title).toBe("a");
		await commands.storyAppendEventV1({ storyId: story.id, channel: "scene", kind: "assistant", body: "비가 왔다. <bgm>rain</bgm>", audienceIds: [] });
		await music.syncStory(story.id);
		expect(music.current?.title).toBe("rain");
		await commands.storyAppendEventV1({ storyId: story.id, channel: "scene", kind: "assistant", body: "<note>x <bgm>off</bgm></note>그쳤다.", audienceIds: [] });
		await music.syncStory(story.id);
		expect(music.current?.title).toBe("rain");
		await commands.storyAppendEventV1({ storyId: story.id, channel: "scene", kind: "assistant", body: "고요. <bgm>off</bgm>", audienceIds: [] });
		await music.syncStory(story.id);
		expect(music.current).toBeNull();
		music.destroy();
	});
});

describe("YouTube 브리지", () => {
	it.each(["play", "pause", "stop"])("준비 전 마지막 음량과 음소거, %s 의도를 적용한다", intent => {
		const initial = { token: "a".repeat(64), playGen: 4, cmd: "open", videoId: VIDEO, startSeconds: 0, volume: 60, muted: false, autoplay: true, loopTrack: false };
		const calls: string[] = [];
		let state = -1;
		let events!: Record<string, () => void>;
		class Player {
			constructor(_: string, options: { events: typeof events }) { events = options.events; }
			getPlayerState() { return state; }
			getCurrentTime() { return 0; }
			getDuration() { return 1; }
			setVolume(v: number) { calls.push(`volume:${v}`); }
			mute() { calls.push("mute"); }
			playVideo() { calls.push("play"); }
		}
		const bridge = { YT: { Player } } as { YT: { Player: typeof Player }; control: (command: unknown) => void };
		const page = { hidden: false, head: { append() {} }, body: { replaceChildren() {} }, createElement: () => ({}), addEventListener() {} };
		const postMessage = vi.fn();
		// Exercise the exact script embedded by Rust without loading an external iframe.
		new Function("window", "document", "YT", "initial", "MusicState", "expectedParentOrigin", "setInterval", playerScript)(bridge, page, bridge.YT, initial, { postMessage }, null, vi.fn());
		const send = (cmd: string, value?: number | boolean) => bridge.control({ cmd, token: initial.token, playGen: initial.playGen, ...(value === undefined ? {} : { value }) });
		send("volume", 40);
		send("volume", 12);
		send("mute", true);
		send("pause");
		send(intent);
		expect(calls).toEqual([]);
		events.onReady();
		expect(calls).toEqual(intent === "play" ? ["volume:12", "mute", "play"] : ["volume:12", "mute"]);
		events.onAutoplayBlocked();
		expect(JSON.parse(postMessage.mock.lastCall![0]).autoplayBlocked).toBe(true);
		state = 1;
		events.onStateChange();
		expect(JSON.parse(postMessage.mock.lastCall![0]).autoplayBlocked).toBe(false);
	});
});

describe("재생 엔진", () => {
	it("play가 늦게 끝나도 일시정지한 오디오를 되살리지 않는다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const delayed = deferred<void>();
		FakeAudio.playImpl = () => delayed.promise;
		const playing = music.playTrack(a.id);
		await vi.waitFor(() => expect(FakeAudio.made[0].play).toHaveBeenCalled());
		music.toggle();
		delayed.resolve();
		await playing;
		expect(playingAudio()).toEqual([]);
		expect(music.paused).toBe(true);
		music.destroy();
	});

	it("A → B → C 전환은 각각 한 번만 세대를 올리고, 늦게 온 A·B는 자기 오디오만 정리한다", async () => {
		const { music, commands } = setup();
		const tracks = await addTracks({ commands, music }, "a.mp3", "b.mp3", "c.mp3");
		await music.refresh();
		const tokens = tracks.map(() => deferred<string>());
		let asked = 0;
		vi.spyOn(commands, "musicStreamTokenV1").mockImplementation(() => tokens[asked++].promise);
		const revoke = vi.spyOn(commands, "musicStreamTokenRevokeV1");
		const before = music.switchGen;
		const plays = tracks.map(t => music.playTrack(t.id));
		await vi.waitFor(() => expect(asked).toBe(3));
		expect(music.switchGen).toBe(before + 3);
		tokens[2].resolve("c".repeat(64));
		await plays[2];
		tokens[0].resolve("a".repeat(64));
		tokens[1].resolve("b".repeat(64));
		await Promise.all(plays);
		const [audioA, audioB, audioC] = FakeAudio.made;
		expect(audioC.play).toHaveBeenCalledTimes(1);
		expect(audioC.paused).toBe(false);
		expect(audioA.play).not.toHaveBeenCalled();
		expect(audioB.play).not.toHaveBeenCalled();
		expect(audioC.pause).not.toHaveBeenCalled();
		expect(revoke.mock.calls.map(([token]) => token).sort()).toEqual(["a".repeat(64), "b".repeat(64)]);
		expect(music.current?.title).toBe("c");
		expect(music.switchGen).toBe(before + 3);
		music.destroy();
	});

	it("토큰이 만료되면 한 번만 새로 받아 마지막 자리에서 잇고, 두 번째는 io_error로 끝낸다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		const issue = vi.spyOn(commands, "musicStreamTokenV1");
		await music.playTrack(a.id);
		const [audio] = FakeAudio.made;
		const first = audio.src;
		vi.spyOn(commands, "musicStreamTokenCheckV1").mockResolvedValue("expired");
		audio.currentTime = 42;
		audio.error = { code: 4, message: "" };
		audio.onerror?.();
		await vi.waitFor(() => expect(audio.play).toHaveBeenCalledTimes(2));
		expect(issue).toHaveBeenCalledTimes(2);
		expect(audio.src).not.toBe(first);
		expect(audio.currentTime).toBe(42);
		expect(music.statusKind).toBe("playing");
		audio.onerror?.();
		await vi.waitFor(() => expect(music.statusKind).toBe("io_error"));
		expect(issue).toHaveBeenCalledTimes(2);
		music.destroy();
	});

	it.each([
		["missing_file", "file_missing"],
		["io_error", "io_error"],
		["valid", "unsupported_codec"],
	] as const)("토큰 상태 %s는 %s로 알린다", async (status, kind) => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.flac");
		await music.playTrack(a.id);
		const [audio] = FakeAudio.made;
		vi.spyOn(commands, "musicStreamTokenCheckV1").mockResolvedValue(status);
		audio.error = { code: 2, message: "" };
		audio.onerror?.();
		await vi.waitFor(() => expect(music.statusKind).toBe(kind));
		if (kind === "unsupported_codec") {
			expect(audio.canPlayType).toHaveBeenCalledWith("audio/flac");
			expect(music.errorMessage).toBe("audio/flac: no");
		}
		expect(toasts).toHaveLength(0);
		music.destroy();
	});

	it("자동 재생이 막히면 알림 없이 기다렸다가 처음 누를 때 이어서 튼다", async () => {
		const { music, commands } = setup();
		const [a] = await addTracks({ commands, music }, "a.mp3");
		FakeAudio.playImpl = async () => {
			FakeAudio.playImpl = async () => {};
			throw new DOMException("blocked", "NotAllowedError");
		};
		await music.playTrack(a.id);
		expect(music.statusKind).toBe("blocked_autoplay");
		expect(toasts).toHaveLength(0);
		window.dispatchEvent(new Event("pointerdown"));
		await vi.waitFor(() => expect(music.statusKind).toBe("playing"));
		expect(FakeAudio.made[0].play).toHaveBeenCalledTimes(2);
		window.dispatchEvent(new Event("pointerdown"));
		await settle();
		expect(FakeAudio.made[0].play).toHaveBeenCalledTimes(2);
		music.destroy();
	});

	it("YouTube는 이 기기의 동의 없이는 브리지를 열지 않는다", async () => {
		const { music, commands } = setup();
		const bridge = vi.spyOn(commands, "musicYtBridgeUrlV1");
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, "주제가");
		await music.refresh();
		await music.playTrack(yt.id);
		expect(music.statusKind).toBe("yt_consent_required");
		expect(music.ytBridgeInfo).toBeNull();
		expect(bridge).not.toHaveBeenCalled();
		music.destroy();
	});

	it("Windows 브리지: ready가 오면 재생, 10초 안에 안 오면 yt_error, 오류 코드와 중복 ended를 가린다", async () => {
		vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
		const { music, commands } = setup({ settings: { allowYoutubeEmbed: true } });
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}?t=5`, "주제가");
		await music.refresh();
		await music.playTrack(yt.id);
		let info = music.ytBridgeInfo!;
		expect(info.expectedBridgeOrigin).toBe("http://127.0.0.1:43219");
		expect(info.channelToken).toMatch(/^[0-9a-f]{64}$/);
		expect(music.ytDockOpen).toBe(true);
		const mount = () => {
			const made = document.createElement("iframe");
			document.body.append(made);
			const sent = vi.spyOn(made.contentWindow!, "postMessage").mockImplementation(() => {});
			music.attachYoutubeFrame(made);
			expect(sent).not.toHaveBeenCalled();
			music.youtubeVisible(true);
			return { made, sent };
		};
		let { made: frame, sent: post } = mount();
		expect(post).toHaveBeenCalledWith(expect.objectContaining({ cmd: "open", videoId: VIDEO, startSeconds: 5, token: info.channelToken, playGen: music.activePlayGen }), info.expectedBridgeOrigin);
		const say = (data: Partial<YtState>, from: Window | null = frame.contentWindow, origin = info.expectedBridgeOrigin) =>
			window.dispatchEvent(new MessageEvent("message", { origin, source: from, data: { token: info.channelToken, playGen: music.activePlayGen, ready: true, state: 1, currentTime: 1, duration: 100, errorCode: null, autoplayBlocked: false, ...data } }));
		say({}, window);
		say({}, frame.contentWindow, "http://127.0.0.1:1");
		expect(music.statusKind).not.toBe("playing");
		say({});
		expect(music.statusKind).toBe("playing");
		vi.advanceTimersByTime(10_000);
		expect(music.statusKind).toBe("playing");
		// What was on its way before the pause is stopped again. What starts after it was started on the video itself.
		music.pause();
		say({ state: 1 });
		expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ cmd: "pause" }), info.expectedBridgeOrigin);
		expect(music.paused).toBe(true);
		say({ state: 2 });
		const told = post.mock.calls.length;
		say({ state: 3 });
		say({ state: 1 });
		expect(music.statusKind).toBe("playing");
		expect(post).toHaveBeenCalledTimes(told);
		const gen = music.switchGen;
		say({ state: 0 });
		say({ state: 0 });
		await vi.waitFor(() => expect(music.statusKind).toBe("idle"));
		expect(music.switchGen).toBe(gen + 1);

		expect(frame.isConnected).toBe(false);
		await music.playTrack(yt.id);
		({ made: frame, sent: post } = mount());
		info = music.ytBridgeInfo!;
		expect(post).toHaveBeenCalledWith(expect.objectContaining({ cmd: "open", playGen: music.activePlayGen }), info.expectedBridgeOrigin);
		vi.advanceTimersByTime(10_000);
		expect(music.statusKind).toBe("yt_error");
		for (const code of [2, 5, 100, 101, 150, 153]) {
			await music.playTrack(yt.id);
			({ made: frame, sent: post } = mount());
			info = music.ytBridgeInfo!;
			say({ errorCode: code });
			expect(music.ytErrorCode).toBe(code);
			expect(music.statusKind).toBe("yt_error");
		}
		music.destroy();
		frame.remove();
	});

	it("시간 초과 뒤 늦은 ready와 재생 이벤트는 재시도 전까지 무시한다", async () => {
		vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
		const { music, commands, emitYt } = setup({ platform: "android", settings: { allowYoutubeEmbed: true } });
		const song = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		const control = vi.spyOn(commands, "musicYtControlV1");
		const close = vi.spyOn(commands, "musicYtCloseV1");
		await music.refresh();
		vi.spyOn(commands, "storyActiveBgmV1").mockResolvedValue(bgm({ trackId: song.id }));
		await music.syncStory("s");
		music.youtubeVisible(true);
		const playGen = music.activePlayGen;
		vi.advanceTimersByTime(10_000);
		expect(music.statusKind).toBe("yt_error");
		emitYt({ playGen });
		emitYt({ playGen, state: 1 });
		expect(music.statusKind).toBe("yt_error");
		expect(music.errorMessage).toBe("timeout");
		expect(control.mock.calls.some(([input]) => input.action.kind === "play")).toBe(false);
		expect(close).toHaveBeenCalledWith(playGen);
		music.leaveStory();
		await music.syncStory("s");
		expect(music.statusKind).toBe("yt_error");
		expect(music.ytDockOpen).toBe(false);
		await music.retry();
		music.youtubeVisible(true);
		expect(music.activePlayGen).toBeGreaterThan(playGen);
		emitYt({ playGen: music.activePlayGen, state: 1 });
		expect(music.playing).toBe(true);
		music.destroy();
	});

	it("Android 음수 좌표 갱신 실패 시 검증 전까지 일시정지를 유지한다", async () => {
		const { music, commands, emitYt } = setup({ platform: "android", settings: { allowYoutubeEmbed: true } });
		const song = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		const bounds = { x: -25, y: -20, width: 256, height: 200 };
		const open = vi.spyOn(commands, "musicYtOpenV1");
		await music.refresh();
		await music.playTrack(song.id);
		music.setYoutubeBounds(bounds);
		music.youtubeVisible(true);
		const playGen = music.activePlayGen;
		expect(open).toHaveBeenCalledWith(expect.objectContaining({ bounds }));
		emitYt({ playGen, state: 1 });
		expect(music.playing).toBe(true);
		const stale = deferred<null>();
		const control = vi.spyOn(commands, "musicYtControlV1").mockReturnValueOnce(stale.promise).mockRejectedValueOnce(new Error("bounds"));
		const moved = { ...bounds, x: -40 };
		const previous = music.setYoutubeBounds(moved);
		const update = music.setYoutubeBounds(moved);
		music.youtubeVisible(true);
		await update;
		stale.resolve(null);
		await previous;
		expect(music.paused).toBe(true);
		expect(control).toHaveBeenCalledWith({ playGen, action: { kind: "pause" } });
		music.youtubeVisible(true);
		music.resume();
		emitYt({ playGen, state: 1 });
		expect(music.paused).toBe(true);
		expect(control.mock.calls.some(([input]) => input.action.kind === "play")).toBe(false);
		await music.setYoutubeBounds(bounds);
		music.youtubeVisible(true);
		music.resume();
		expect(control).toHaveBeenLastCalledWith({ playGen, action: { kind: "play" } });
		music.destroy();
	});

	it("Android 네이티브 플레이어: 취소된 전환은 자기 세대만 닫고 상태 이벤트는 현재 세대만 받는다", async () => {
		const { music, commands, emitYt } = setup({ platform: "android", settings: { allowYoutubeEmbed: true } });
		const yt = await commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		const [a] = await addTracks({ commands, music }, "a.mp3");
		await music.refresh();
		const opening = deferred<null>();
		const open = vi.spyOn(commands, "musicYtOpenV1").mockReturnValueOnce(opening.promise);
		const close = vi.spyOn(commands, "musicYtCloseV1");
		const first = music.playTrack(yt.id);
		expect(open).not.toHaveBeenCalled();
		music.setYoutubeBounds({ x: 0, y: 0, width: 199, height: 200 });
		music.youtubeVisible(true);
		expect(open).not.toHaveBeenCalled();
		music.setYoutubeBounds({ x: 0, y: 0, width: 256, height: 200 });
		music.youtubeVisible(true);
		await vi.waitFor(() => expect(open).toHaveBeenCalledTimes(1));
		const stale = open.mock.calls[0][0].playGen;
		await music.playTrack(a.id);
		opening.resolve(null);
		await first;
		expect(close.mock.calls.map(([gen]) => gen)).toContain(stale);
		expect(close).not.toHaveBeenCalledWith(null);
		await music.playTrack(yt.id);
		music.youtubeVisible(true);
		const gen = open.mock.calls[1][0].playGen;
		expect(open.mock.calls[1][0]).toMatchObject({ videoId: VIDEO, autoplay: false, volume: 60, muted: false, bounds: { width: 256, height: 200 } });
		emitYt({ playGen: stale, state: 1 });
		expect(music.statusKind).not.toBe("playing");
		emitYt({ playGen: gen, state: 1 });
		expect(music.statusKind).toBe("playing");
		emitYt({ playGen: gen, autoplayBlocked: true });
		expect(music.statusKind).toBe("blocked_autoplay");
		emitYt({ playGen: gen, state: 1, autoplayBlocked: true });
		expect(music.playing).toBe(true);
		const control = vi.spyOn(commands, "musicYtControlV1");
		music.youtubeVisible(false);
		music.resume();
		music.toggle();
		emitYt({ playGen: gen, state: 1 });
		emitYt({ playGen: gen, state: 0 });
		expect(music.paused).toBe(true);
		expect(control.mock.calls.every(([input]) => input.action.kind === "pause")).toBe(true);
		music.youtubeVisible(true);
		music.resume();
		expect(control.mock.calls.at(-1)?.[0].action.kind).toBe("play");
		music.destroy();
		expect(close).toHaveBeenLastCalledWith(null);
	});

	it("Browser Mode B는 임베드하지 않고 검증된 외부 링크만 준다 (RPC 0건)", async () => {
		const fetchImpl = vi.fn(async () => new Response("{}", { status: 200 })) as unknown as typeof fetch;
		const transport = createRemoteHttpTransport({
			remoteInfo: { mode: "browser", hostName: "PC", hostDeviceId: "d", storyDatabaseId: "db", role: "chat", peerKind: "browser", restoreGeneration: "1", visibilityEpoch: "1", viewPort: 1 },
			fetchImpl,
			autoConnectStream: false,
		});
		const { music } = setup({ transport });
		await music.refresh();
		expect(music.tracks).toEqual([]);
		const item: PlayableItem = { key: "yt", title: "주제가", artist: "", album: "", source: { kind: "youtube", videoId: VIDEO, startSeconds: 7 } };
		await music.playItem(item);
		expect(music.statusKind).toBe("browser_external_only");
		expect(music.externalUrl).toBe(`https://www.youtube.com/watch?v=${VIDEO}&t=7s`);
		expect(music.ytBridgeInfo).toBeNull();
		const external = vi.spyOn(window, "open").mockReturnValue(null);
		music.toggle();
		expect(external).toHaveBeenCalledWith(music.externalUrl, "_blank", "noopener,noreferrer");
		music.destroy();
		expect(fetchImpl).not.toHaveBeenCalled();
		transport.dispose?.();
	});
});

describe("앱과 함께 (반응성)", () => {
	async function openApp() {
		const transport = createMockTransport();
		const app = createApp(transport);
		await app.load();
		await app.change({ music: { ...app.settings!.music, fadeMs: 0 } });
		const [a] = await addTracks({ commands: transport.commands, music: app.music }, "a.mp3");
		await app.music.refresh();
		return { app, transport, a };
	}

	it("TTS가 실제로 들리는 동안만 음악을 duckPercent만큼 줄인다", async () => {
		const { app, transport, a } = await openApp();
		vi.spyOn(transport.commands, "speechV1").mockResolvedValue({ mimeType: "audio/mp3", dataBase64: "QQ==" });
		await app.music.playTrack(a.id);
		const audio = FakeAudio.made[0];
		flushSync();
		expect(audio.volume).toBeCloseTo(0.6);
		await app.speech.say("1:1", "안녕", null);
		flushSync();
		expect(app.speech.audible).toBe(true);
		expect(audio.volume).toBeCloseTo(0.12);
		app.speech.stop();
		flushSync();
		expect(audio.volume).toBeCloseTo(0.6);
		app.destroy();
	});

	it("externalMedia로는 YouTube가 열리지 않고, 기기 동의를 거두면 바로 닫힌다", async () => {
		const { app, transport } = await openApp();
		const yt = await transport.commands.musicTrackAddYoutubeV1(`https://youtu.be/${VIDEO}`, null);
		await app.music.refresh();
		const bridge = vi.spyOn(transport.commands, "musicYtBridgeUrlV1");
		await app.change({ externalMedia: true });
		await app.music.playTrack(yt.id);
		expect(app.music.statusKind).toBe("yt_consent_required");
		expect(bridge).not.toHaveBeenCalled();
		await app.change({ music: { ...app.settings!.music, allowYoutubeEmbed: true } });
		await app.music.playTrack(yt.id);
		expect(bridge).toHaveBeenCalledTimes(1);
		expect(app.music.ytBridgeInfo).not.toBeNull();
		const close = vi.spyOn(transport.commands, "musicYtCloseV1");
		await app.change({ music: { ...app.settings!.music, allowYoutubeEmbed: false } });
		flushSync();
		expect(app.music.ytBridgeInfo).toBeNull();
		expect(app.music.ytDockOpen).toBe(false);
		expect(app.music.statusKind).toBe("yt_consent_required");
		expect(close).toHaveBeenCalledWith(null);
		app.destroy();
	});

	it("위장 모드를 켜면 음악이 바로 멈춘다", async () => {
		const { app, a } = await openApp();
		await app.music.playTrack(a.id);
		await app.changeNotify({ disguiseMode: true });
		flushSync();
		expect(FakeAudio.made[0].paused).toBe(true);
		expect(app.music.current).toBeNull();
		app.destroy();
	});
});

describe("원격 Mode B의 음악 설정은 이 기기에 남는다", () => {
	const remoteInfo = { mode: "app" as const, hostId: "h", hostName: "PC", hostDeviceId: "d", storyDatabaseId: "db-r", role: "manage" as const, peerKind: "app" as const, restoreGeneration: "1", visibilityEpoch: "1", viewPort: 1 };

	it("불러올 때 이 기기 설정을 덮어 쓰고, 바꾸면 이 기기에 저장하며 실패하면 되돌린다", async () => {
		const base = createMockTransport();
		const own = { ...DEFAULT_MUSIC, volume: 33, allowYoutubeEmbed: true };
		const get = vi.spyOn(base.commands, "musicSettingsGetV1").mockResolvedValue(own);
		const app = createApp({ ...base, remote: true, remoteInfo });
		await app.load();
		expect(get).toHaveBeenCalled();
		expect(app.settings?.music).toEqual(own);
		const set = vi.spyOn(base.commands, "musicSettingsSetV1").mockImplementation(async music => ({ ...own, ...music }));
		const host = vi.spyOn(base.commands, "appSettingsSetV1");
		await app.change({ music: { ...own, volume: 80 } });
		expect(set).toHaveBeenCalledWith({ ...own, volume: 80 });
		expect(host).not.toHaveBeenCalled();
		expect(app.settings?.music.volume).toBe(80);
		set.mockRejectedValueOnce({ code: "IO", message: "disk", retryable: false });
		await app.change({ music: { ...own, volume: 10 } });
		expect(app.settings?.music.volume).toBe(80);
		expect(toasts.length).toBeGreaterThan(0);
		get.mockResolvedValue({ ...own, volume: 44 });
		app.resyncRemote();
		await vi.waitFor(() => expect(app.settings?.music.volume).toBe(44));
		app.destroy();
	});
});
