import { untrack } from "svelte";
import type {
	MusicArtV1 as Look,
	MusicLibraryV1_Serialize as Library,
	MusicSettingsV1_Serialize as Settings,
	MusicTrackV1_Serialize as Track,
	MusicYtActionV1 as YtAction,
	MusicYtBoundsV1 as Bounds,
	MusicYtStateEventV1 as YtState,
	StoryActiveBgmResultV1_Serialize as ActiveBgm,
	StoryBgmFallbackV1_Serialize as Fallback,
} from "$/lib/bindings";
import type { ReadingPosition } from "./game.svelte";
import { musicChannel } from "$/lib/ipc/musicChannel";
import type { TaskTransport } from "$/lib/ipc/transport";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { byName } from "./listing.svelte";
import { computeEffectiveVolume, DEFAULT_MUSIC, fileNameOf, mimeOf, musicStreamUrl, overrideKey, platformOf, youtubeWatchUrl, type Order, type Platform } from "./music";

export type MusicStatus = "idle" | "playing" | "paused" | "blocked_autoplay" | "file_missing" | "unsupported_codec" | "io_error" | "yt_consent_required" | "yt_error" | "browser_external_only";
export type Repeat = "off" | "all" | "one";
export interface PlayableItem {
	key: string;
	title: string;
	artist: string;
	album: string;
	source: { kind: "local"; trackId: string; fileName: string } | { kind: "youtube"; videoId: string; startSeconds: number | null };
}
/** What a picture of an album is asked for by. */
export type ArtOf = ({ kind: "local"; trackId: string } | { kind: "youtube"; videoId: string }) & { look?: Look | null };
export const artOf = ({ id, source, art }: Track): ArtOf => ({ ...(source.kind === "youtube" ? { kind: "youtube", videoId: source.videoId } : { kind: "local", trackId: id }), look: art });
/** Who plays it, and where it is from. */
export const creditsOf = ({ artist, album }: { artist: string; album: string | null }) => [artist, album].filter(Boolean).join(" · ");
export interface YtBridgeInfo {
	url: string;
	channelToken: string;
	expectedBridgeOrigin: string;
}
/** What plays next: one item in its queue. */
interface Next {
	item: PlayableItem;
	queue: PlayableItem[];
	index: number;
	startAt?: number;
}
type Origin = "story" | "manual" | "preview";
/** Where someone is in a game, so that music follows them there. */
export interface MusicPlace {
	anchor: ReadingPosition | null;
	previewPlace: string | null;
}
type YtCommand = { cmd: "play" | "pause" | "stop" } | { cmd: "seek" | "volume"; value: number } | { cmd: "mute"; value: boolean };
interface LocalAttempt {
	gen: number;
	audio: HTMLAudioElement;
	token: string | null;
	item: PlayableItem & { source: { kind: "local" } };
	retried: boolean;
	recovering: boolean;
	released: boolean;
}
interface YtAttempt {
	/** The bridge keeps its original ID when a pause takes ownership. */
	gen: number;
	owner: number;
	item: PlayableItem & { source: { kind: "youtube" } };
	ready: boolean;
	opened: boolean;
	paused: boolean;
	/** The player said that it stopped, so what plays after that was started by the person on the video itself. */
	stopped: boolean;
	boundsFailed: boolean;
}

export interface MusicDeps {
	transport: TaskTransport;
	settings: () => Settings | null;
	disguised: () => boolean;
	/** Speech is coming out now, so music steps back. */
	audible: () => boolean;
	/** How the person wants what is played arranged. */
	order?: () => Order;
	fence: () => { expectedVisibilityEpoch: string | null; expectedRestoreGeneration: string | null };
	personaEpoch: () => number;
	databaseId: (storyId: string) => Promise<string | null>;
	platform?: Platform;
}

const EMPTY: Library = { version: 1, folders: [], tracks: [], playlists: [], localDefaultOverrides: {}, localCueOverrides: {} };
const YT_ERRORS = new Set([2, 5, 100, 101, 150, 153]);
const READY_TIMEOUT_MS = 10_000;
const MEDIA_ERR_NETWORK = 2;
const MEDIA_ERR_SRC_NOT_SUPPORTED = 4;
export const MIN_YOUTUBE_SIDE = 200;
const DEFAULT_BOUNDS: Bounds = { x: 0, y: 0, width: 256, height: MIN_YOUTUBE_SIDE };

const isLocal = (item: PlayableItem): item is LocalAttempt["item"] => item.source.kind === "local";
const notAllowed = (error: unknown) => (error as { name?: unknown } | null)?.name === "NotAllowedError";
const reason = (error: unknown) => (error && typeof error === "object" && "message" in error ? String(error.message) : String(error));

export function itemOf(track: Track): PlayableItem {
	const { source } = track;
	return {
		key: `track:${track.id}`,
		title: track.title,
		artist: track.artist,
		album: track.album ?? "",
		source: source.kind === "youtube" ? { kind: "youtube", videoId: source.videoId, startSeconds: source.startSeconds } : { kind: "local", trackId: track.id, fileName: source.fileName },
	};
}

/** The one player of the app. It lives beside every page, so music goes on while pages change. */
export function createMusic(deps: MusicDeps) {
	const { commands } = deps.transport;
	const platform = deps.platform ?? platformOf();
	const browser = deps.transport.remoteInfo?.mode === "browser";
	const music = () => deps.settings() ?? DEFAULT_MUSIC;
	const raf = (cb: () => void) => (typeof requestAnimationFrame === "function" ? requestAnimationFrame(cb) : setTimeout(cb, 16));
	const caf = (id: number | ReturnType<typeof setTimeout>) => (typeof cancelAnimationFrame === "function" && typeof id === "number" ? cancelAnimationFrame(id) : clearTimeout(id));

	let library = $state.raw<Library>(EMPTY);
	let libraryRead = false;
	let loading = $state(false);
	let scanningFolders = $state.raw<string[]>([]);
	let queue = $state.raw<PlayableItem[]>([]);
	let queueIndex = $state(-1);
	/** What plays, in the order it was given. */
	let given: PlayableItem[] = [];
	let repeat = $state<Repeat>("off");
	let shuffle = $state(false);
	let current = $state.raw<PlayableItem | null>(null);
	let statusKind = $state<MusicStatus>("idle");
	let buffering = $state(false);
	let currentTime = $state(0);
	let duration = $state(0);
	let errorMessage = $state<string | null>(null);
	let ytErrorCode = $state<number | null>(null);
	let ytDockOpen = $state(false);
	let ytBridgeInfo = $state.raw<YtBridgeInfo | null>(null);
	let activePlayGen = $state(0);
	let activeStoryCue = $state<string | null>(null);
	let externalUrl = $state<string | null>(null);
	let origin = $state<Origin | null>(null);

	let switchGen = 0;
	let switching = false;
	let userPaused = false;
	let leavePaused = false;
	let ytScreenVisible = false;
	let fadeFactor = 1;
	let cancelFade: (() => void) | null = null;
	let local: LocalAttempt | null = null;
	let yt: YtAttempt | null = null;
	let channel: ReturnType<typeof musicChannel> | null = null;
	let attached: HTMLIFrameElement | null = null;
	let readyTimer: ReturnType<typeof setTimeout> | undefined;
	let endedGen = -1;
	let ytBounds = DEFAULT_BOUNDS;
	let boundsRevision = 0;
	let ytSent: { volume: number; muted: boolean } | null = null;
	let gesture: (() => void) | null = null;
	let destroyed = false;

	let storyId: string | null = null;
	let storySync = 0;
	let manualIntentGen = 0;
	let lastPlace: MusicPlace | null = null;
	// Personal music owns the single audio engine even while paused.
	let manualOwned = $state(false);
	let personalQueue = $state.raw<PlayableItem[]>([]);
	let personalGiven: PlayableItem[] = [];
	let recentKeys = $state.raw<string[]>([]);
	function rememberPlayed() {
		if (origin !== "manual" || !current || !trackOf(current)) return;
		const key = current.key;
		if (recentKeys[0] !== key) recentKeys = [key, ...recentKeys.filter(item => item !== key)].slice(0, 30);
	}
	let storyTarget: string | null = null;
	const owns = (gen: number) => !destroyed && switchGen === gen && !deps.disguised();
	const fits = (bounds: Bounds) => bounds.width >= MIN_YOUTUBE_SIDE && bounds.height >= MIN_YOUTUBE_SIDE;
	const visible = () => ytScreenVisible && !yt?.boundsFailed && fits(ytBounds) && !deps.disguised() && music().allowYoutubeEmbed && (typeof document === "undefined" || !document.hidden);

	const volumeOf = (factor: number) => {
		const m = music();
		return computeEffectiveVolume({ baseVolume: m.volume, muted: m.muted, disguised: deps.disguised(), fadeFactor: factor, ducking: deps.audible(), duckPercent: m.duckPercent });
	};
	function applyVolume() {
		if (local) local.audio.volume = volumeOf(fadeFactor);
		if (!yt) return;
		const next = { volume: Math.round(volumeOf(1) * 100), muted: music().muted || deps.disguised() };
		if (ytSent?.volume !== next.volume) ytCommand({ cmd: "volume", value: next.volume });
		if (ytSent?.muted !== next.muted) ytCommand({ cmd: "mute", value: next.muted });
		ytSent = next;
	}

	/** Moves the fade of local music toward `to`. Stops early once another change took over. */
	function fade(to: number, gen: number): Promise<void> {
		const ms = music().fadeMs;
		cancelFade?.();
		const from = fadeFactor;
		if (ms <= 0 || from === to || !local) {
			fadeFactor = to;
			applyVolume();
			return Promise.resolve();
		}
		return new Promise(done => {
			const began = performance.now();
			const finish = () => {
				cancelFade = null;
				done();
			};
			const step = () => {
				if (!owns(gen)) return finish();
				const k = Math.min(1, (performance.now() - began) / ms);
				fadeFactor = from + (to - from) * k;
				applyVolume();
				if (k >= 1) finish();
				else frame = raf(step);
			};
			let frame = raf(step);
			cancelFade = () => {
				caf(frame);
				finish();
			};
		});
	}

	function cancelGesture() {
		gesture?.();
		gesture = null;
	}
	/** The browser refused to start sound unasked. The next touch or key starts it. */
	function awaitGesture(resume: () => void) {
		cancelGesture();
		if (typeof window === "undefined") return;
		const go = () => {
			cancelGesture();
			resume();
		};
		window.addEventListener("pointerdown", go, true);
		window.addEventListener("keydown", go, true);
		gesture = () => {
			window.removeEventListener("pointerdown", go, true);
			window.removeEventListener("keydown", go, true);
		};
	}

	function fail(kind: MusicStatus, message: string | null = null) {
		statusKind = kind;
		errorMessage = message;
		buffering = false;
	}

	function releaseLocal(att: LocalAttempt) {
		if (att.released) return;
		att.released = true;
		const a = att.audio;
		a.onplaying = a.onpause = a.onwaiting = a.ontimeupdate = a.ondurationchange = a.onended = a.onerror = null;
		a.pause();
		a.removeAttribute?.("src");
		a.load?.();
		if (att.token) void commands.musicStreamTokenRevokeV1(att.token).catch(() => {});
		if (local === att) local = null;
	}

	function ytCommand(command: YtCommand) {
		if (!yt?.opened || (command.cmd === "play" && (!visible() || yt.paused || !owns(yt.owner)))) return;
		if (platform !== "android") return channel?.send(yt.gen, command);
		const action: YtAction = command.cmd === "seek" || command.cmd === "volume" || command.cmd === "mute" ? ({ kind: command.cmd, value: command.value } as YtAction) : { kind: command.cmd };
		const att = yt;
		void commands.musicYtControlV1({ action, playGen: att.gen }).catch(error => {
			// If an unverified player cannot be paused, close that session.
			if (yt === att && command.cmd === "pause" && !visible()) failYoutube(null, reason(error));
		});
	}
	/** `gen` closes only the player of that change; null closes whatever plays. */
	function releaseYoutube(gen: number | null) {
		clearTimeout(readyTimer);
		if (yt && platform !== "android") channel?.send(yt.gen, { cmd: "stop" });
		if (!browser && platform === "android" && (yt || gen === null)) void commands.musicYtCloseV1(gen).catch(() => {});
		yt = null;
		ytSent = null;
	}
	function closeDock() {
		channel?.dispose();
		channel = null;
		attached = null;
		ytBridgeInfo = null;
		ytDockOpen = false;
		ytScreenVisible = false;
	}

	const loopsOne = () => (origin === "manual" && repeat === "one") || (origin === "story" && queue.length === 1);
	const live = (att: LocalAttempt, gen = att.gen) => !att.released && local === att && att.gen === gen && owns(gen);
	function invalidate() {
		switching = false;
		cancelFade?.();
		cancelGesture();
		activePlayGen = ++switchGen;
		return switchGen;
	}

	function arranged(items: PlayableItem[]): PlayableItem[] {
		const order = deps.order?.() ?? "none";
		if (order === "none") return items;
		const byTitle = (a: PlayableItem, b: PlayableItem) => byName(a.title, b.title);
		const added = (item: PlayableItem) => Number(trackOf(item)?.addedAtMs ?? 0);
		const compare = {
			title: byTitle,
			artist: (a: PlayableItem, b: PlayableItem) => Number(!a.artist) - Number(!b.artist) || byName(a.artist, b.artist) || byTitle(a, b),
			added: (a: PlayableItem, b: PlayableItem) => added(b) - added(a) || byTitle(a, b),
		}[order];
		return items.toSorted(compare);
	}
	/** After the person chose another order. What plays goes on. */
	function rearrange() {
		personalQueue = arranged(personalGiven);
		if (origin !== "manual") return;
		queue = personalQueue;
		queueIndex = queue.findIndex(item => item.key === current?.key);
	}

	async function transitionTo(next: Next | null, why: Origin, target = storyTarget, keepQueue = false): Promise<void> {
		if (destroyed || deps.disguised()) return;
		const gen = invalidate();
		switching = true;
		errorMessage = null;
		ytErrorCode = null;
		externalUrl = null;
		const leaving = local;
		if (leaving) {
			await fade(0, gen);
			if (!owns(gen) || local !== leaving) return;
			releaseLocal(leaving);
		}
		if (!owns(gen)) return;
		switching = false;
		userPaused = leavePaused = false;
		storyTarget = why === "story" ? target : null;
		if (yt) releaseYoutube(yt.gen);
		origin = next ? why : null;
		current = next?.item ?? null;
		if (!next) {
			if (!keepQueue) queue = given = [];
		} else if (next.queue !== queue) {
			given = next.queue;
			queue = why === "manual" ? arranged(given) : given;
		}
		if (next && why === "manual") personalQueue = queue;
		queueIndex = next ? (queue === next.queue ? next.index : queue.indexOf(next.item)) : -1;
		currentTime = next?.startAt ?? 0;
		duration = 0;
		buffering = false;
		statusKind = "idle";
		if (!next) return closeDock();
		if (isLocal(next.item)) {
			closeDock();
			await playLocal(next.item, gen, next.startAt ?? 0);
		} else await playYoutube(next.item as YtAttempt["item"], gen);
	}

	function wire(att: LocalAttempt) {
		const a = att.audio;
		const mine = () => live(att) && !userPaused && !leavePaused;
		a.onplaying = () => {
			if (!mine()) return;
			statusKind = "playing";
			buffering = false;
		};
		a.onpause = () => {
			if (mine() && !a.ended && statusKind === "playing") statusKind = "paused";
		};
		a.onwaiting = () => void (mine() && (buffering = true));
		a.ontimeupdate = () => void (mine() && (currentTime = a.currentTime));
		a.ondurationchange = () => void (mine() && Number.isFinite(a.duration) && (duration = a.duration));
		a.onended = () => void (mine() && advance(true));
		a.onerror = () => void (mine() && recover(att));
	}

	async function playLocal(item: LocalAttempt["item"], gen: number, startAt: number) {
		const own = new Audio();
		own.crossOrigin = "anonymous";
		const att: LocalAttempt = { gen, audio: own, token: null, item, retried: false, recovering: false, released: false };
		buffering = true;
		try {
			att.token = await commands.musicStreamTokenV1(item.source.trackId);
		} catch (error) {
			if (owns(gen)) fail((error as { code?: string })?.code === "MUSIC_NOT_FOUND" ? "file_missing" : "io_error", reason(error));
			return releaseLocal(att);
		}
		// Tag reads may replace the metadata for the same track while issuing its token.
		if (!owns(gen) || current?.key !== item.key) return releaseLocal(att);
		wire(att);
		own.src = musicStreamUrl(att.token, platform);
		if (startAt > 0) own.currentTime = startAt;
		local = att;
		fadeFactor = music().fadeMs > 0 ? 0 : 1;
		applyVolume();
		await start(att);
	}

	async function start(att: LocalAttempt): Promise<void> {
		const gen = att.gen;
		if (!live(att, gen)) return;
		try {
			await att.audio.play();
		} catch (error) {
			if (!live(att, gen)) return;
			if (notAllowed(error)) {
				fail("blocked_autoplay");
				awaitGesture(() => void (live(att, gen) && start(att)));
				return;
			}
			if (att.audio.error) return recover(att);
			return fail("io_error", reason(error));
		}
		if (!live(att, gen)) {
			// A newer resume may already own this element.
			if (att.released || userPaused || leavePaused || deps.disguised()) att.audio.pause();
			return;
		}
		if (att.audio.paused === true) return;
		statusKind = "playing";
		rememberPlayed();
		buffering = false;
		errorMessage = null;
		await fade(1, gen);
	}

	/** Tells an expired link, a file gone, a disk that failed, and a format this device cannot play apart. */
	async function recover(att: LocalAttempt): Promise<void> {
		const gen = att.gen;
		if (att.recovering || !live(att, gen)) return;
		att.recovering = true;
		const code = att.audio.error?.code;
		const at = att.audio.currentTime || currentTime;
		if (code !== MEDIA_ERR_NETWORK && code !== MEDIA_ERR_SRC_NOT_SUPPORTED) return fail("io_error", att.audio.error?.message || null);
		const status = att.token ? await commands.musicStreamTokenCheckV1(att.token).catch(() => "io_error" as const) : "expired";
		if (!live(att, gen)) return;
		if (status === "expired" && !att.retried) {
			att.retried = true;
			let token: string;
			try {
				token = await commands.musicStreamTokenV1(att.item.source.trackId);
			} catch (error) {
				if (live(att, gen)) fail("file_missing", reason(error));
				return;
			}
			if (!live(att, gen)) return void commands.musicStreamTokenRevokeV1(token).catch(() => {});
			att.token = token;
			att.audio.src = musicStreamUrl(token, platform);
			att.audio.currentTime = at;
			att.recovering = false;
			return start(att);
		}
		att.audio.pause();
		if (status === "missing_file") return fail("file_missing", att.item.title);
		if (status === "valid") {
			const mime = mimeOf(att.item.source.fileName);
			return fail("unsupported_codec", `${mime ?? att.item.source.fileName}: ${(mime && att.audio.canPlayType?.(mime)) || "no"}`);
		}
		fail("io_error", att.item.title);
	}

	async function playYoutube(item: YtAttempt["item"], gen: number) {
		const { videoId, startSeconds } = item.source;
		if (browser) {
			externalUrl = youtubeWatchUrl(videoId, startSeconds);
			return fail("browser_external_only");
		}
		if (!music().allowYoutubeEmbed) return fail("yt_consent_required");
		if (!owns(gen)) return;
		const att: YtAttempt = { gen, owner: gen, item, ready: false, opened: false, paused: false, stopped: false, boundsFailed: false };
		yt = att;
		buffering = true;
		if (platform !== "android" && !ytBridgeInfo) {
			try {
				const url = await commands.musicYtBridgeUrlV1();
				if (yt !== att || !owns(gen)) return;
				const parsed = new URL(url);
				ytBridgeInfo = { url, channelToken: parsed.hash.slice(1), expectedBridgeOrigin: parsed.origin };
			} catch (error) {
				if (yt !== att || !owns(gen)) return;
				return failYoutube(null, reason(error));
			}
		}
		if (!owns(gen) || yt !== att) return;
		if (!music().allowYoutubeEmbed) return revokeYoutube();
		ytDockOpen = true;
		await openVisiblePlayer(att);
	}

	/** Both the iframe and the screen measurement can arrive first. */
	async function openVisiblePlayer(att: YtAttempt) {
		if (yt !== att || !owns(att.owner) || !ytDockOpen || !visible() || att.opened || att.paused) return;
		if (platform !== "android" && !channel) return;
		const { videoId, startSeconds } = att.item.source;
		att.opened = true;
		ytSent = { volume: Math.round(volumeOf(1) * 100), muted: music().muted };
		// Repeat goes through advance(), so visibility is checked on every start.
		const options = { videoId, ...ytSent, loopTrack: false };
		armReady(att);
		if (platform !== "android") {
			channel?.send(att.gen, { cmd: "open", ...options, startSeconds: startSeconds ?? 0, autoplay: true });
			return;
		}
		try {
			// Native creation is asynchronous. Wait for its ready event to authorize play.
			await commands.musicYtOpenV1({ ...options, startSeconds, autoplay: false, playGen: att.gen, bounds: ytBounds });
		} catch (error) {
			if (yt !== att || !owns(att.owner)) return;
			return failYoutube(null, reason(error));
		}
		if (yt !== att || !owns(att.owner)) return void commands.musicYtCloseV1(att.gen).catch(() => {});
		if (!visible() || att.paused) ytCommand({ cmd: "pause" });
	}
	function armReady(att: YtAttempt) {
		clearTimeout(readyTimer);
		readyTimer = setTimeout(() => {
			if (yt === att && owns(att.owner) && !att.ready) failYoutube(null, "timeout");
		}, READY_TIMEOUT_MS);
	}
	function failYoutube(code: number | null, message: string | null) {
		cancelGesture();
		if (yt) releaseYoutube(yt.gen);
		closeDock();
		ytErrorCode = code;
		fail("yt_error", message);
	}

	function onYtState(state: YtState) {
		const att = yt;
		if (!att?.opened || state.playGen !== att.gen || !owns(att.owner)) return;
		const firstReady = state.ready && !att.ready;
		if (firstReady) {
			att.ready = true;
			clearTimeout(readyTimer);
		}
		if (state.currentTime != null && Number.isFinite(state.currentTime)) currentTime = state.currentTime;
		if (state.duration && Number.isFinite(state.duration)) duration = state.duration;
		if (state.errorCode != null && YT_ERRORS.has(state.errorCode)) return failYoutube(state.errorCode, null);
		if (att.paused && state.state === 2) att.stopped = true;
		if (att.paused && att.stopped && (state.state === 1 || state.state === 3) && visible()) {
			manualIntentGen++;
			userPaused = leavePaused = att.paused = att.stopped = false;
		}
		if (!visible() || att.paused) {
			if (state.state === 1 || state.state === 3) ytCommand({ cmd: "pause" });
			return;
		}
		if (!state.ready) return;
		if (firstReady && platform === "android" && state.state !== 1) {
			ytSent = null;
			applyVolume();
			ytCommand({ cmd: "play" });
		}
		if (state.autoplayBlocked && state.state !== 1) {
			fail("blocked_autoplay");
			return awaitGesture(() => void (yt === att && ytCommand({ cmd: "play" })));
		}
		if (state.state === 1) {
			cancelGesture();
			statusKind = "playing";
			rememberPlayed();
			buffering = false;
		} else if (state.state === 2) {
			statusKind = "paused";
			buffering = false;
		} else if (state.state === 3) buffering = true;
		else if (state.state === 0 && endedGen !== att.gen) {
			endedGen = att.gen;
			void advance(true);
		}
	}

	function pickNext(step: 1 | -1, auto: boolean): number | null {
		if (!queue.length) return null;
		if (auto && loopsOne()) return queueIndex;
		if (origin === "manual" && shuffle && step === 1 && queue.length > 1) {
			let i = queueIndex;
			while (i === queueIndex) i = Math.floor(Math.random() * queue.length);
			return i;
		}
		const i = queueIndex + step;
		if (i >= 0 && i < queue.length) return i;
		return (origin === "manual" && repeat === "all") || origin === "story" ? (i + queue.length) % queue.length : null;
	}
	async function advance(auto: boolean, step: 1 | -1 = 1) {
		if (destroyed || deps.disguised() || (auto && (userPaused || leavePaused))) return;
		if (!auto) manualIntentGen++;
		const i = pickNext(step, auto);
		if (i === null) {
			if (auto && origin === "manual") await releaseManual(true);
			else if (auto && origin === "preview") await stopPreview();
			else if (auto) await transitionTo(null, origin ?? "story");
			return;
		}
		const list = queue;
		await transitionTo({ item: list[i], queue: list, index: i }, origin ?? "manual");
	}

	/** Stops everything at once, without a fade. */
	function silenceNow() {
		storySync++;
		manualIntentGen++;
		invalidate();
		userPaused = leavePaused = false;
		activeStoryCue = externalUrl = errorMessage = null;
		ytErrorCode = null;
		currentTime = duration = 0;
		if (local) releaseLocal(local);
		if (yt || ytBridgeInfo) releaseYoutube(null);
		closeDock();
		current = null;
		origin = null;
		storyTarget = null;
		manualOwned = false;
		personalQueue = personalGiven = [];
		recentKeys = [];
		queue = given = [];
		queueIndex = -1;
		statusKind = "idle";
		buffering = false;
	}
	/** The consent to YouTube on this device was taken back. */
	function revokeYoutube() {
		const was = yt !== null || current?.source.kind === "youtube";
		if (yt) invalidate();
		clearTimeout(readyTimer);
		yt = null;
		ytSent = null;
		closeDock();
		if (!browser) void commands.musicYtCloseV1(null).catch(() => {});
		if (was) fail("yt_consent_required");
	}

	async function pausePlayback(fadeOut: boolean) {
		const gen = invalidate();
		buffering = false;
		const att = local;
		if (att) {
			att.gen = gen;
			att.recovering = false;
			if (fadeOut && !att.audio.paused) await fade(0, gen);
			if (!live(att, gen)) return;
			att.audio.pause();
		} else if (yt) {
			yt.owner = gen;
			activePlayGen = yt.gen;
			yt.paused = true;
			yt.stopped = false;
			ytCommand({ cmd: "pause" });
			if (!yt.ready) {
				releaseYoutube(yt.gen);
				closeDock();
			}
		}
		if (current) statusKind = "paused";
	}
	function pause() {
		manualIntentGen++;
		userPaused = true;
		leavePaused = false;
		void pausePlayback(false);
	}
	function resume() {
		if (destroyed || deps.disguised()) return;
		if (!current && queue.length) {
			void playManual({ item: queue[0], queue, index: 0 });
			return;
		}
		manualIntentGen++;
		if (yt && !visible()) {
			// It starts once it is in sight.
			userPaused = leavePaused = yt.paused = false;
			return;
		}
		resumePlayback();
	}
	function resumePlayback() {
		userPaused = leavePaused = false;
		cancelGesture();
		if (local) {
			const att = local;
			att.gen = invalidate();
			void start(att);
		} else if (yt && owns(yt.owner)) {
			yt.paused = false;
			ytCommand({ cmd: "play" });
		} else if (current) void transitionTo({ item: current, queue: queue.length ? queue : [current], index: Math.max(0, queueIndex), startAt: currentTime }, origin ?? "manual");
	}
	function toggle() {
		if (destroyed || deps.disguised()) return;
		if (statusKind === "browser_external_only" && externalUrl) {
			window.open(externalUrl, "_blank", "noopener,noreferrer");
		} else if (statusKind === "playing" || buffering) pause();
		else resume();
	}

	async function refresh() {
		loading = true;
		try {
			library = await commands.musicLibraryGetV1();
			libraryRead = true;
			void readTags();
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			loading = false;
		}
	}
	const unread = () => library.tracks.filter(x => x.album == null && x.available && x.source.kind !== "youtube").length;
	let readingTags = false;
	/** Files are asked for their names and albums a few at a time, so that a new folder shows at once. */
	async function readTags() {
		if (readingTags) return;
		readingTags = true;
		try {
			for (let left = unread(); left && !destroyed; ) {
				library = await commands.musicTagsReadV1();
				const now = unread();
				if (now >= left) break;
				left = now;
			}
			const known = current && library.tracks.find(x => current!.key === `track:${x.id}`);
			if (known) current = itemOf(known);
		} catch {
			// The names of the files are still there.
		} finally {
			readingTags = false;
		}
	}
	/** Pictures that were asked for, the small ones of lists and the few that were seen large. */
	const arts = { small: new Map<string, Promise<string | null>>(), large: new Map<string, Promise<string | null>>() };
	const MOST_ARTS = { small: 300, large: 12 };
	/** The address of the picture of an album. YouTube is asked only where it may be shown. */
	function art(of: ArtOf, large = false): Promise<string | null> {
		if (of.kind === "youtube") return Promise.resolve(!browser && music().allowYoutubeEmbed ? `https://i.ytimg.com/vi/${encodeURIComponent(of.videoId)}/${large ? "maxresdefault" : "mqdefault"}.jpg` : null);
		const size = large ? "large" : "small";
		const known = arts[size].get(of.trackId);
		if (known) return known;
		const asked = commands.musicTrackArtV1(of.trackId, large).then(
			jpeg => jpeg && `data:image/jpeg;base64,${jpeg}`,
			() => null,
		);
		arts[size].set(of.trackId, asked);
		if (arts[size].size > MOST_ARTS[size]) arts[size].delete(arts[size].keys().next().value!);
		return asked;
	}
	const tracksByKey = $derived(new Map(library.tracks.map(track => [`track:${track.id}`, track])));
	/** The track of the library that an item was made of. A story can name a video that is not kept there. */
	const trackOf = (item: PlayableItem | null) => (item ? tracksByKey.get(item.key) : undefined);
	/** Runs a change of the library, then reads it again. */
	async function edit<T>(work: () => Promise<T>): Promise<T | null> {
		try {
			const done = await work();
			await refresh();
			return done;
		} catch (error) {
			showError(t("error.save"), error);
			return null;
		}
	}

	async function rescanFolder(folderId: string) {
		scanningFolders = [...scanningFolders, folderId];
		try {
			library = await commands.musicFolderRescanV1(folderId);
			libraryRead = true;
			void readTags();
			return true;
		} catch (error) {
			showError(t("error.load"), error);
			return false;
		} finally {
			scanningFolders = scanningFolders.filter(id => id !== folderId);
		}
	}

	const available = (id: string | null | undefined) => {
		const track = id ? library.tracks.find(x => x.id === id && x.available) : undefined;
		return track ? itemOf(track) : null;
	};
	function fallbackItem(fallback: Fallback | null): PlayableItem | null {
		if (!fallback) return null;
		if (fallback.kind === "youtube") return { key: `yt:${fallback.videoId}:${fallback.startSeconds ?? 0}`, title: fallback.title, artist: "", album: "", source: { kind: "youtube", videoId: fallback.videoId, startSeconds: fallback.startSeconds } };
		const wanted = fallback.fileName.toLowerCase();
		const usable = library.tracks.filter(x => x.available);
		const match = usable.find(x => fileNameOf(x) === fallback.fileName) ?? usable.find(x => fileNameOf(x)?.toLowerCase() === wanted);
		return match ? itemOf(match) : null;
	}
	const single = (item: PlayableItem | null): Next | null => (item ? { item, queue: [item], index: 0 } : null);
	/** This device's own pick first, then what the story names, then what it falls back to. */
	function plan(result: ActiveBgm, dbId: string | null, id: string): { next: Next; key: string } | null {
		if (result.kind === "cue") {
			const own = dbId && result.normalizedLabel ? library.localCueOverrides[overrideKey(dbId, id, result.normalizedLabel)] : undefined;
			const next = single(available(own) ?? available(result.trackId) ?? fallbackItem(result.fallback));
			return next && { next, key: `cue:${result.normalizedLabel}:${next.item.key}` };
		}
		const own = dbId ? library.localDefaultOverrides[overrideKey(dbId, id)] : undefined;
		const direct = available(own) ?? available(result.trackId);
		if (direct) return { next: single(direct)!, key: `default:${direct.key}` };
		const list = result.playlistId ? library.playlists.find(p => p.id === result.playlistId) : undefined;
		const items = (list?.trackIds ?? []).map(available).filter((x): x is PlayableItem => x !== null);
		if (list && items.length) {
			const index = 0;
			return { next: { item: items[index], queue: items, index }, key: `default:playlist:${list.id}` };
		}
		const next = single(fallbackItem(result.fallback));
		return next && { next, key: `default:${next.item.key}` };
	}

	/** Marks the story now open on screen before its first BGM lookup finishes. */
	function enterStory(id: string) {
		if (storyId === id) return;
		storyId = id;
		lastPlace = null;
	}

	/** Resolve current story intent; a manual selection retains ownership until explicitly released. */
	async function syncStory(id: string, where: MusicPlace | null = lastPlace) {
		const ask = ++storySync;
		const intent = manualIntentGen;
		enterStory(id);
		lastPlace = where;
		const epoch = deps.personaEpoch();
		const requested = () => !destroyed && !deps.disguised() && ask === storySync && storyId === id && epoch === deps.personaEpoch();
		const fresh = () => intent === manualIntentGen && requested();
		const asked = deps.fence();
		let result: ActiveBgm;
		try {
			result = await commands.storyActiveBgmV1({ storyId: id, gameEnabled: where !== null, ...where, ...asked });
		} catch {
			return;
		}
		if (!requested()) return;
		const seen = deps.fence();
		if ((seen.expectedVisibilityEpoch !== null && result.visibilityEpoch !== seen.expectedVisibilityEpoch) || (seen.expectedRestoreGeneration !== null && result.restoreGeneration !== seen.expectedRestoreGeneration)) return;
		activeStoryCue = result.kind === "cue" ? result.label : null;
		if (!fresh() || manualOwned) return;
		if (deps.disguised() || !music().autoplayInStory) return;
		if (result.kind === "disabled" || result.kind === "none") {
			storyTarget = null;
			if (origin === "story" || origin === "preview") await transitionTo(null, "story");
			return;
		}
		if (result.kind === "stop") {
			if (storyTarget === "stop" && !current) return;
			storyTarget = "stop";
			if (current) await transitionTo(null, "story");
			return;
		}
		if (!libraryRead) await refresh();
		if (!fresh() || manualOwned) return;
		const dbId = await deps.databaseId(id).catch(() => null);
		if (!fresh() || manualOwned) return;
		const chosen = plan(result, dbId, id);
		if (!chosen) {
			storyTarget = null;
			if (origin === "story" || origin === "preview") await transitionTo(null, "story");
			if (fresh() && !current && result.fallback?.kind === "local") fail("file_missing", result.fallback.title);
			return;
		}
		if (userPaused && chosen.next.item.key === current?.key) return;
		if (origin === "story" && current && !switching && chosen.key === storyTarget) {
			if (leavePaused && !userPaused) resumePlayback();
			return;
		}
		await transitionTo(chosen.next, "story", chosen.key);
	}

	/** Personal music owns the engine until stopped or naturally exhausted. */
	async function playManual(next: Next | null) {
		if (destroyed || deps.disguised() || !next || next.queue.some(item => trackOf(item)?.purpose === "bgm")) return;
		manualIntentGen++;
		manualOwned = true;
		if (next.queue !== personalQueue) personalGiven = next.queue;
		personalQueue = arranged(personalGiven);
		storyTarget = null;
		await transitionTo(next, "manual");
	}

	async function releaseManual(keepQueue = false) {
		if (destroyed || deps.disguised() || !manualOwned) return;
		const intent = ++manualIntentGen;
		await transitionTo(null, "manual", null, keepQueue);
		if (destroyed || deps.disguised() || intent !== manualIntentGen) return;
		manualOwned = false;
		if (storyId) await syncStory(storyId);
	}

	function toggleManual() {
		if (destroyed || deps.disguised()) return;
		if (manualOwned && origin === "manual" && current) toggle();
		else if (personalQueue.length) void playManual({ item: personalQueue[0], queue: personalQueue, index: 0 });
	}
	function advanceManual(step: 1 | -1) {
		if (manualOwned && origin === "manual") return advance(false, step);
		const index = step === 1 ? 0 : personalQueue.length - 1;
		const item = personalQueue[index];
		if (item) return playManual({ item, queue: personalQueue, index });
	}

	async function playPreview(next: Next | null) {
		if (destroyed || deps.disguised() || manualOwned || !next) return;
		manualIntentGen++;
		await transitionTo(next, "preview");
	}
	async function stopPreview() {
		if (destroyed || deps.disguised() || manualOwned || origin !== "preview") return;
		const intent = ++manualIntentGen;
		await transitionTo(null, "preview");
		if (destroyed || deps.disguised() || intent !== manualIntentGen) return;
		if (storyId) await syncStory(storyId);
	}

	const unlistenYt = deps.transport.events.musicYtState?.listen(event => onYtState(event.payload));
	function youtubeVisible(verified: boolean) {
		const before = visible();
		ytScreenVisible = verified && ytDockOpen && !deps.disguised() && (typeof document === "undefined" || !document.hidden);
		if (!yt) return;
		if (visible()) {
			if (yt.opened && !before) ytCommand({ cmd: "play" });
			void openVisiblePlayer(yt);
		} else if (yt.opened && !yt.paused) {
			cancelGesture();
			yt.paused = true;
			yt.stopped = false;
			ytCommand({ cmd: "pause" });
			buffering = false;
			statusKind = "paused";
		}
	}
	const onVisibility = () => {
		if (document.hidden) youtubeVisible(false);
	};
	if (typeof document !== "undefined") document.addEventListener("visibilitychange", onVisibility);

	let allowed = music().allowYoutubeEmbed;
	const stopEffects = $effect.root(() => {
		$effect(() => {
			void [music().volume, music().muted, music().duckPercent, deps.audible(), deps.disguised()];
			untrack(applyVolume);
		});
		$effect(() => {
			const allow = music().allowYoutubeEmbed;
			untrack(() => {
				if (allowed && !allow) revokeYoutube();
				allowed = allow;
			});
		});
		$effect(() => {
			if (deps.disguised()) untrack(silenceNow);
		});
	});

	return {
		get library() {
			return library;
		},
		get tracks() {
			return library.tracks;
		},
		get folders() {
			return library.folders;
		},
		get playlists() {
			return library.playlists;
		},
		get loading() {
			return loading;
		},
		get scanningFolders() {
			return scanningFolders;
		},
		get queue() {
			return queue;
		},
		get manualActive() { return manualOwned; },
		get manualQueue() { return personalQueue; },
		get manualQueueIndex() { return origin === "manual" ? queueIndex : -1; },
		get manualCurrent() { return origin === "manual" ? current : null; },
		get manualStatusKind(): MusicStatus { return origin === "manual" ? statusKind : "idle"; },
		get manualPlaying() { return origin === "manual" && (statusKind === "playing" || buffering); },
		get recent() {
			return recentKeys.flatMap(key => {
				const track = tracksByKey.get(key);
				return track?.available ? [itemOf(track)] : [];
			});
		},
		get queueIndex() {
			return queueIndex;
		},
		get repeat() {
			return repeat;
		},
		set repeat(value: Repeat) {
			repeat = value;
		},
		get shuffle() {
			return shuffle;
		},
		set shuffle(value: boolean) {
			shuffle = value;
		},
		get current() {
			return current;
		},
		get playing() {
			return statusKind === "playing";
		},
		get paused() {
			return statusKind === "paused";
		},
		get buffering() {
			return buffering;
		},
		get currentTime() {
			return currentTime;
		},
		get duration() {
			return duration;
		},
		get statusKind() {
			return statusKind;
		},
		get errorMessage() {
			return errorMessage;
		},
		get ytErrorCode() {
			return ytErrorCode;
		},
		get ytDockOpen() {
			return ytDockOpen;
		},
		get ytBridgeInfo() {
			return ytBridgeInfo;
		},
		get activePlayGen() {
			return activePlayGen;
		},
		get activeStoryCue() {
			return activeStoryCue;
		},
		/** A checked watch link, where YouTube cannot be shown here. */
		get externalUrl() {
			return externalUrl;
		},
		/** Whether what plays was chosen by a story or by the person. */
		get origin() {
			return origin;
		},
		/** Goes up once for every change of what plays. */
		get switchGen() {
			return switchGen;
		},

		refresh,
		art,
		async pickFolder(recursive = true) {
			const folder = await edit(() => commands.musicPickFolderV1(recursive));
			if (folder) await rescanFolder(folder.id);
			return folder;
		},
		pickFiles: () => edit(() => commands.musicPickFilesV1()),

		removeFolder: (folderId: string) => edit(() => commands.musicFolderRemoveV1(folderId)),
		rescanFolder,
		cancelScan: (folderId: string) => commands.musicFolderScanCancelV1(folderId).catch(() => null),
		addLocalFile: (path: string) => edit(() => commands.musicTrackAddLocalV1(path)),
		addYoutube: (url: string, title: string | null = null) => edit(() => commands.musicTrackAddYoutubeV1(url, title)),
		updateTrack: (trackId: string, title: string, artist: string, album: string, tags: string[]) => edit(() => commands.musicTrackUpdateV1(trackId, title, artist, album, tags)),
		setArt: (trackId: string, look: Look | null) => edit(() => commands.musicTrackArtSetV1(trackId, look)),
		trackOf,
		/** Of what is in the library now, so that a changed picture is seen at once. */
		pictureOf(item: PlayableItem | null): ArtOf | null {
			const track = trackOf(item);
			return track ? artOf(track) : (item?.source ?? null);
		},
		removeTrack: (trackId: string) => edit(() => commands.musicTrackRemoveV1(trackId)),
		upsertPlaylist: (playlistId: string | null, name: string, trackIds: string[]) => edit(() => commands.musicPlaylistUpsertV1(playlistId, name, trackIds)),
		removePlaylist: (playlistId: string) => edit(() => commands.musicPlaylistRemoveV1(playlistId)),
		setCueOverride: (dbId: string, id: string, label: string, trackId: string | null) => edit(() => commands.musicCueOverrideSetV1(dbId, id, label, trackId)),
		setDefaultOverride: (dbId: string, id: string, trackId: string | null) => edit(() => commands.musicDefaultOverrideSetV1(dbId, id, trackId)),
		pruneMissing: () => edit(() => commands.musicPruneMissingV1()),
		async openYoutubeExternal(videoId: string, startSeconds: number | null = null) {
			if (deps.disguised()) return;
			try {
				await commands.musicOpenYoutubeExternalV1(videoId, startSeconds);
			} catch (error) {
				showError(t("error.load"), error);
			}
		},

		playItem: (item: PlayableItem, list: PlayableItem[] = [item]) => playManual({ item, queue: list, index: Math.max(0, list.indexOf(item)) }),
		playTrack(trackId: string, listIds?: string[]) {
			const list = (listIds ?? [trackId]).map(available).filter((x): x is PlayableItem => x !== null);
			const index = list.findIndex(x => x.key === `track:${trackId}`);
			return playManual(index < 0 ? null : { item: list[index], queue: list, index });
		},
		playPlaylist(playlistId: string, trackId?: string, keepThroughScenes = true) {
			const list = (library.playlists.find(p => p.id === playlistId)?.trackIds ?? []).map(available).filter((x): x is PlayableItem => x !== null);
			const index = trackId === undefined ? list.indexOf(arranged(list)[0]) : list.findIndex(item => item.key === `track:${trackId}`);
			const next = list[index] ? { item: list[index], queue: list, index } : null;
			return keepThroughScenes ? playManual(next) : playPreview(next);
		},
		previewTrack(trackId: string) { const item = available(trackId); return playPreview(item ? { item, queue: [item], index: 0 } : null); },
		previewPlaylist(playlistId: string, trackId?: string) {
			const list = (library.playlists.find(p => p.id === playlistId)?.trackIds ?? []).map(available).filter((x): x is PlayableItem => x !== null);
			const index = trackId === undefined ? 0 : list.findIndex(item => item.key === `track:${trackId}`);
			return playPreview(list[index] ? { item: list[index], queue: list, index } : null);
		},
		stopPreview,
		toggleManual,
		nextManual: () => advanceManual(1),
		previousManual: () => advanceManual(-1),
		arranged,
		rearrange,
		pause,
		resume,
		toggle,
		stop: () => releaseManual(),
		next: () => advance(false, 1),
		previous: () => advance(false, -1),
		seek(seconds: number) {
			const to = Math.max(0, Math.min(seconds, duration || seconds));
			if (local) local.audio.currentTime = to;
			else if (visible() && !yt?.paused) ytCommand({ cmd: "seek", value: to });
			currentTime = to;
		},
		/** Tries what failed once more, from where it stopped. */
		retry() {
			if (!current || deps.disguised()) return;
			manualIntentGen++;
			return transitionTo({ item: current, queue: queue.length ? queue : [current], index: Math.max(0, queueIndex), startAt: currentTime }, origin ?? "manual");
		},

		/** The iframe of the bridge loaded. Only then can it be told what to play. */
		attachYoutubeFrame(frameElement: HTMLIFrameElement) {
			if (!ytBridgeInfo || platform === "android") return;
			if (attached !== frameElement) {
				channel?.dispose();
				channel = musicChannel(frameElement, ytBridgeInfo.url, onYtState);
				attached = frameElement;
			}
			if (yt) void openVisiblePlayer(yt);
		},
		/** Where the native player of Android sits on screen. */
		async setYoutubeBounds(bounds: Bounds) {
			const revision = ++boundsRevision;
			ytBounds = bounds;
			if (!fits(bounds)) return youtubeVisible(false);
			const att = yt;
			if (!att?.opened || platform !== "android") return;
			try {
				await commands.musicYtControlV1({ action: { kind: "bounds", value: bounds }, playGen: att.gen });
				if (yt === att && revision === boundsRevision) att.boundsFailed = false;
			} catch {
				if (yt !== att || revision !== boundsRevision) return;
				att.boundsFailed = true;
				youtubeVisible(false);
			}
		},
		youtubeVisible,
		/** The person closed the dock: YouTube stops at once. */
		closeYoutube() {
			if (!yt && !ytBridgeInfo) return;
			manualIntentGen++;
			invalidate();
			userPaused = true;
			buffering = false;
			releaseYoutube(null);
			closeDock();
			if (current?.source.kind === "youtube") statusKind = "paused";
		},

		enterStory,
		syncStory,
		/** The story database a story belongs to, which scopes what this device picked for it. */
		databaseId: (id: string) => deps.databaseId(id).catch(() => null),
		/** Leaving a story pauses what the story played, unless set to keep it. What the person played stays. */
		leaveStory() {
			storySync++;
			storyId = null;
			lastPlace = null;
			activeStoryCue = null;
			// A failed session must not turn into a resumable pause on re-entry.
			if (statusKind === "yt_error") return;
			const pending = switching || (buffering && statusKind !== "playing") || local?.recovering;
			if (!manualOwned && (pending || (origin === "story" && music().onLeaveStory === "pause") || origin === "preview")) {
				leavePaused = !userPaused;
				void pausePlayback(true);
			}
		},
		/** Who may see what changed: an answer asked before is not used. */
		onTurnOver() {
			silenceNow();
			storyId = null;
			lastPlace = null;
		},
		onDisguise(disguised: boolean) {
			if (disguised) silenceNow();
		},
		destroy() {
			if (destroyed) return;
			const hadYoutube = yt !== null || ytBridgeInfo !== null;
			destroyed = true;
			switchGen++;
			storySync++;
			cancelGesture();
			cancelFade?.();
			clearTimeout(readyTimer);
			if (local) releaseLocal(local);
			if (hadYoutube) releaseYoutube(null);
			closeDock();
			stopEffects();
			void unlistenYt?.then(off => off());
			if (typeof document !== "undefined") document.removeEventListener("visibilitychange", onVisibility);
		},
	};
}
export type Music = ReturnType<typeof createMusic>;
