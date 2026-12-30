import type { MusicSettingsV1_Serialize as MusicSettings, MusicTrackV1_Serialize as Track, StoryBgmFallbackV1_Serialize as BgmFallback } from "$/lib/bindings";
import { parse } from "./people";

export const MAX_BGM_INNER_BYTES = 256;
export const MAX_BGM_LABEL_CHARS = 48;
export const MAX_START_SECONDS = 86400;
const MAX_CUES = 32;
const MAX_MOOD_CHARS = 160;
const MAX_TITLE_CHARS = 120;
const MAX_FILE_CHARS = 160;
const UNIT = "\u001f";
const VIDEO = /^[A-Za-z0-9_-]{11}$/;
const UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const YOUTUBE_HOSTS = new Set(["youtube.com", "www.youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be", "www.youtube-nocookie.com"]);
const encoder = new TextEncoder();
const bytes = (text: string) => encoder.encode(text).length;
const chars = (text: string) => [...text].length;
const CONTROL = /\p{Cc}/u;

export const DEFAULT_MUSIC: MusicSettings = { autoplayInStory: true, allowYoutubeEmbed: false, volume: 60, muted: false, fadeMs: 800, duckPercent: 20, onLeaveStory: "pause" };

/** Clamped like the engine does, so any stored shape reads as settings. */
export function normalizeMusicSettings(raw: unknown): MusicSettings {
	const given = raw && typeof raw === "object" && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
	const flag = (key: keyof MusicSettings) => (typeof given[key] === "boolean" ? (given[key] as boolean) : (DEFAULT_MUSIC[key] as boolean));
	const whole = (key: keyof MusicSettings, max: number) => {
		const value = given[key];
		return typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(0, Math.round(value))) : (DEFAULT_MUSIC[key] as number);
	};
	return {
		autoplayInStory: flag("autoplayInStory"),
		allowYoutubeEmbed: flag("allowYoutubeEmbed"),
		volume: whole("volume", 100),
		muted: flag("muted"),
		fadeMs: whole("fadeMs", 3000),
		duckPercent: whole("duckPercent", 100),
		onLeaveStory: given.onLeaveStory === "keep" ? "keep" : "pause",
	};
}

export const validVideo = (id: string, start: number | null = null) => VIDEO.test(id) && (start === null || (Number.isSafeInteger(start) && start >= 0 && start <= MAX_START_SECONDS));

export function youtubeWatchUrl(videoId: string, startSeconds: number | null = null): string {
	if (!validVideo(videoId, startSeconds)) throw new Error("VALIDATION_ERROR");
	return `https://www.youtube.com/watch?v=${videoId}${startSeconds === null ? "" : `&t=${startSeconds}s`}`;
}

const U32 = 0xffffffff;
function u32(digits: string): number | null {
	if (!/^\d+$/.test(digits)) return null;
	const n = Number(digits);
	return n <= U32 ? n : null;
}
/** `90`, `1m30s`, `1h2m3s`, as YouTube writes a start. */
function seconds(text: string): number | null {
	let rest = text;
	let total = 0;
	for (const [unit, mul] of [["h", 3600], ["m", 60], ["s", 1]] as const) {
		const at = rest.indexOf(unit);
		if (at < 0) continue;
		const n = u32(rest.slice(0, at));
		if (n === null || n * mul > U32 || total + n * mul > U32) return null;
		total += n * mul;
		rest = rest.slice(at + 1);
	}
	if (rest === "" && text !== "") return total;
	return rest === text ? u32(text) : null;
}

export interface ParsedYoutube {
	videoId: string;
	startSeconds: number | null;
	url: string;
}

/** A YouTube link as the engine takes it, or null. */
export function parseYoutubeUrl(raw: string): ParsedYoutube | null {
	if (bytes(raw) > 4096 || /[\\\0\s]|\p{Cc}/u.test(raw)) return null;
	const split = raw.indexOf("://");
	if (split < 0) return null;
	const authority = raw.slice(split + 3).split(/[/?#]/)[0];
	let url: URL;
	try {
		url = new URL(raw);
	} catch {
		return null;
	}
	if (!authority || /[@%]/.test(authority) || url.protocol !== "https:" || url.username || url.password || url.port) return null;
	const host = url.hostname;
	if (!YOUTUBE_HOSTS.has(host)) return null;
	const parts = url.pathname.replace(/\/+$/, "").split("/");
	let video: string | null = null;
	if (host === "youtu.be") {
		if (parts.length !== 2 || parts[0] !== "") return null;
		video = parts[1];
	} else if (parts.length === 3 && parts[0] === "" && ["embed", "shorts", "live"].includes(parts[1])) video = parts[2];
	else if (!(parts.length === 2 && parts[0] === "" && parts[1] === "watch")) return null;
	let start: number | null = null;
	for (const [key, value] of url.searchParams) {
		if (key === "v") {
			if (video !== null && video !== value) return null;
			video = value;
		} else if (key === "t" || key === "start") {
			const n = seconds(value);
			if (n === null || (start !== null && start !== n)) return null;
			start = n;
		}
	}
	if (video === null || !validVideo(video, start)) return null;
	return { videoId: video, startSeconds: start, url: youtubeWatchUrl(video, start) };
}

/** Folded to a single spaced line, or null when it cannot name a scene. */
function collapse(raw: string): string | null {
	const collapsed = raw.split(/\s+/u).filter(Boolean).join(" ");
	const count = chars(collapsed);
	const valid = count >= 1 && count <= MAX_BGM_LABEL_CHARS && !CONTROL.test(collapsed) && !/[<>/\\:]/.test(collapsed) && collapsed !== "." && collapsed !== "..";
	return valid ? collapsed : null;
}
export const normalizeBgmLabel = (raw: string): string | null => collapse(raw)?.toLowerCase() ?? null;
export const isStopLabel = (normalized: string) => normalized === "off" || normalized === "none" || normalized === "stop";

/** `rest` starts with `<bgm` as a whole tag name. */
export const isBgmHead = (rest: string) => /^<bgm(?=[>/ \t\r\n]|$)/i.test(rest);

/** The complete `<bgm>` that starts at `at`. `inner` is absent for `<bgm .../>`. */
export function bgmTagAt(body: string, at: number): { end: number; inner?: [number, number] } | null {
	const afterName = at + 4;
	const gt = body.indexOf(">", afterName);
	if (gt < 0 || gt - afterName > MAX_BGM_INNER_BYTES) return null;
	const head = body.slice(afterName, gt);
	if (bytes(head) > MAX_BGM_INNER_BYTES) return null;
	const innerStart = gt + 1;
	if (head.trimEnd().endsWith("/")) return { end: innerStart };
	let cursor = innerStart;
	for (;;) {
		const cand = body.indexOf("<", cursor);
		if (cand < 0) return null;
		if (cand - innerStart > MAX_BGM_INNER_BYTES || bytes(body.slice(innerStart, cand)) > MAX_BGM_INNER_BYTES) return null;
		const tail = body.slice(cand);
		if (/^<\/bgm/i.test(tail)) {
			const afterClose = tail.slice(5);
			const spaces = afterClose.length - afterClose.trimStart().length;
			if (afterClose[spaces] === ">") return { end: cand + 5 + spaces + 1, inner: [innerStart, cand] };
		}
		cursor = cand + 1;
	}
}

/** While a reply streams, a `<bgm` at `at` with no end yet may still become a tag. */
export function mayBecomeBgm(body: string, at: number): boolean {
	const head = body.slice(at + 4);
	const gt = head.indexOf(">");
	const fits = (text: string, max: number) => text.length <= max && bytes(text) <= max;
	if (gt < 0) return fits(head, MAX_BGM_INNER_BYTES);
	return fits(head.slice(0, gt), MAX_BGM_INNER_BYTES) && !head.slice(0, gt).trimEnd().endsWith("/") && fits(head.slice(gt + 1), MAX_BGM_INNER_BYTES + 6);
}

const OTHER_HIDDEN = /^<(updatevar|recall|note)(?=[>/ \t\r\n]|$)/i;

export type BgmDirective = { kind: "stop" } | { kind: "play"; label: string };

/** Every complete `<bgm>` of a reply outside the other hidden tags, in reading order. */
export function extractBgmDirectives(body: string): BgmDirective[] {
	const out: BgmDirective[] = [];
	let i = 0;
	while (i < body.length) {
		const lt = body.indexOf("<", i);
		if (lt < 0) break;
		const rest = body.slice(lt);
		if (isBgmHead(rest)) {
			const tag = bgmTagAt(body, lt);
			if (tag) {
				const label = tag.inner ? collapse(body.slice(...tag.inner)) : null;
				if (label) out.push(isStopLabel(label.toLowerCase()) ? { kind: "stop" } : { kind: "play", label });
				i = tag.end;
				continue;
			}
			i = lt + 1;
			continue;
		}
		const other = OTHER_HIDDEN.exec(rest);
		if (other) {
			const gt = body.indexOf(">", lt + other[0].length);
			if (gt < 0) break;
			i = gt + 1;
			if (body.slice(lt + other[0].length, gt).trimEnd().endsWith("/")) continue;
			const close = new RegExp(`</${other[1]}(?=[>\\s])`, "ig");
			close.lastIndex = i;
			const found = close.exec(body);
			if (!found) break;
			const endGt = body.indexOf(">", found.index);
			if (endGt < 0) break;
			i = endGt + 1;
			continue;
		}
		i = lt + 1;
	}
	return out;
}

export interface StoryBgmCue {
	label: string;
	mood: string;
	trackId: string | null;
	fallback: BgmFallback | null;
}
export interface StoryBgmConfig {
	enabled: boolean;
	autoSwitch: boolean;
	defaultTrackId: string | null;
	defaultPlaylistId: string | null;
	defaultFallback: BgmFallback | null;
	cues: StoryBgmCue[];
}
export const NO_BGM: StoryBgmConfig = { enabled: false, autoSwitch: false, defaultTrackId: null, defaultPlaylistId: null, defaultFallback: null, cues: [] };

/** Words that point at a place on some device, which must never travel with a story. */
export function namesAPath(text: string): boolean {
	const lower = text.toLowerCase();
	return /[a-z]:[\\/]/.test(lower) || ["\\\\", "/users/", "/home/", "/storage/", "file://", "content://"].some(p => lower.includes(p));
}
const plainText = (text: string, min: number, max: number) => chars(text) >= min && chars(text) <= max && !CONTROL.test(text) && !namesAPath(text);
export const validTitle = (text: string) => text.trim() !== "" && plainText(text, 1, MAX_TITLE_CHARS);
export const validMood = (text: string) => plainText(text, 0, MAX_MOOD_CHARS);
export const validFileName = (name: string) =>
	chars(name) >= 1 && chars(name) <= MAX_FILE_CHARS && !/[/\\:\0]/.test(name) && !CONTROL.test(name) && name !== "." && name !== ".." && !/[ .]$/.test(name);
/** A cue name the story may use: a label, not a word that means silence. */
export function validCueLabel(label: string): boolean {
	const normalized = normalizeBgmLabel(label);
	return normalized !== null && !isStopLabel(normalized);
}
const validId = (id: unknown): id is string | null | undefined => id === null || id === undefined || (typeof id === "string" && UUID_V4.test(id));
const has = (value: Record<string, unknown>, allowed: string[]) => Object.keys(value).every(key => allowed.includes(key));
const isObject = (value: unknown): value is Record<string, unknown> => !!value && typeof value === "object" && !Array.isArray(value);

function readFallback(value: unknown): BgmFallback | null | undefined {
	if (value === null || value === undefined) return null;
	if (!isObject(value)) return undefined;
	if (value.kind === "youtube" && has(value, ["kind", "videoId", "startSeconds", "title"])) {
		const start = value.startSeconds ?? null;
		if (typeof value.videoId !== "string" || (start !== null && typeof start !== "number") || typeof value.title !== "string") return undefined;
		return validVideo(value.videoId, start as number | null) && validTitle(value.title) ? { kind: "youtube", videoId: value.videoId, startSeconds: start as number | null, title: value.title } : undefined;
	}
	if (value.kind === "local" && has(value, ["kind", "fileName", "title"])) {
		if (typeof value.fileName !== "string" || typeof value.title !== "string") return undefined;
		return validFileName(value.fileName) && validTitle(value.title) ? { kind: "local", fileName: value.fileName, title: value.title } : undefined;
	}
	return undefined;
}

/** What the engine would take as `meta.bgm`, or null. */
export function validateBgmConfig(value: unknown): StoryBgmConfig | null {
	if (!isObject(value) || bytes(JSON.stringify(value)) > 16 * 1024) return null;
	if (!has(value, ["enabled", "autoSwitch", "defaultTrackId", "defaultPlaylistId", "defaultFallback", "cues"])) return null;
	const { enabled = false, autoSwitch = false, defaultTrackId = null, defaultPlaylistId = null, cues = [] } = value;
	if (typeof enabled !== "boolean" || typeof autoSwitch !== "boolean" || !validId(defaultTrackId) || !validId(defaultPlaylistId)) return null;
	if (defaultTrackId && defaultPlaylistId) return null;
	const defaultFallback = readFallback(value.defaultFallback);
	if (defaultFallback === undefined || !Array.isArray(cues) || cues.length > MAX_CUES) return null;
	const labels = new Set<string>();
	const read: StoryBgmCue[] = [];
	for (const cue of cues) {
		if (!isObject(cue) || !has(cue, ["label", "mood", "trackId", "fallback"]) || typeof cue.label !== "string") return null;
		const label = normalizeBgmLabel(cue.label);
		const mood = cue.mood ?? "";
		const fallback = readFallback(cue.fallback);
		if (!label || isStopLabel(label) || labels.has(label) || typeof mood !== "string" || !validMood(mood) || !validId(cue.trackId) || fallback === undefined) return null;
		labels.add(label);
		read.push({ label: cue.label, mood, trackId: (cue.trackId as string | null | undefined) ?? null, fallback });
	}
	return { enabled, autoSwitch, defaultTrackId: defaultTrackId ?? null, defaultPlaylistId: defaultPlaylistId ?? null, defaultFallback, cues: read };
}

/** The music a story keeps. One that is missing or not valid plays nothing. */
export function bgmConfigOf(story: { metaJson: string }): StoryBgmConfig {
	const saved = parse(story.metaJson).bgm;
	return (saved != null && validateBgmConfig(saved)) || structuredClone(NO_BGM);
}

/** A meta patch for a changed setting. A default track and a default playlist push each other out. Throws when the engine would refuse it. */
export function withBgmConfig(metaJson: string, change: Partial<StoryBgmConfig>): Record<string, unknown> {
	const next = { ...bgmConfigOf({ metaJson }), ...change };
	if (change.defaultTrackId) next.defaultPlaylistId = null;
	else if (change.defaultPlaylistId) next.defaultTrackId = null;
	const valid = validateBgmConfig(next);
	if (!valid) throw new Error("VALIDATION_ERROR");
	return { bgm: valid };
}

export type Platform = "windows" | "android" | "mac" | "linux";
export function platformOf(agent = typeof navigator === "undefined" ? "" : navigator.userAgent): Platform {
	if (/Android/i.test(agent)) return "android";
	if (/Windows/i.test(agent)) return "windows";
	if (/Mac OS X|Macintosh/i.test(agent)) return "mac";
	return "linux";
}
export const musicStreamUrl = (token: string, platform: Platform = platformOf()) =>
	platform === "windows" || platform === "android" ? `http://music.localhost/t/${token}` : `music://localhost/t/${token}`;

/** Where this device keeps its own pick for a story, or for one scene of it. */
export function overrideKey(dbId: string, storyId: string, normalizedLabel?: string | null): string {
	return normalizedLabel ? `${dbId}${UNIT}${storyId}${UNIT}${normalizedLabel}` : `${dbId}${UNIT}${storyId}`;
}

export interface VolumeInput {
	baseVolume: number;
	muted: boolean;
	disguised: boolean;
	fadeFactor: number;
	ducking: boolean;
	duckPercent: number;
}
const unit = (n: number) => (Number.isFinite(n) ? Math.min(1, Math.max(0, n)) : 0);
export function computeEffectiveVolume({ baseVolume, muted, disguised, fadeFactor, ducking, duckPercent }: VolumeInput): number {
	if (muted || disguised) return 0;
	return unit((baseVolume / 100) * unit(fadeFactor) * (ducking ? duckPercent / 100 : 1));
}

export function formatDuration(sec: number): string {
	if (!Number.isFinite(sec) || sec < 0) return "0:00";
	const whole = Math.floor(sec);
	const [h, m, s] = [Math.floor(whole / 3600), Math.floor((whole % 3600) / 60), whole % 60];
	const two = (n: number) => String(n).padStart(2, "0");
	return h ? `${h}:${two(m)}:${two(s)}` : `${m}:${two(s)}`;
}

/** A song and every file it is kept in. `track` is the one that stands for them. */
export interface Song {
	track: Track;
	copies: Track[];
}
/** Names a program gives to what it saves, which say nothing of the song. */
const CODE_NAME = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\./i;
/** Files with the same title, player and album are one song. Without a player the title may be only "Track 01", so it is left alone. */
export function songsOf(tracks: readonly Track[]): Song[] {
	const songs = new Map<string, Track[]>();
	for (const track of tracks) {
		const same = track.source.kind === "youtube" || !track.artist.trim() ? track.id : JSON.stringify([track.title, track.artist, track.album ?? ""].map(word => word.trim().toLocaleLowerCase()));
		const copies = songs.get(same);
		if (copies) copies.push(track);
		else songs.set(same, [track]);
	}
	const rank = (track: Track) => (track.available ? 0 : 2) + (CODE_NAME.test(fileNameOf(track) ?? "") ? 1 : 0);
	return [...songs.values()].map(copies => ({ copies, track: copies.reduce((best, one) => (rank(one) < rank(best) ? one : best)) }));
}

/** The leaf name of a local track. */
export function fileNameOf(track: Track): string | null {
	return track.source.kind === "youtube" ? null : track.source.fileName;
}
const MIME: Record<string, string> = { mp3: "audio/mpeg", ogg: "audio/ogg", oga: "audio/ogg", opus: "audio/ogg", wav: "audio/wav", flac: "audio/flac", m4a: "audio/mp4", aac: "audio/aac", webm: "audio/webm" };
export function mimeOf(name: string): string | null {
	const dot = name.lastIndexOf(".");
	return dot > 0 ? (MIME[name.slice(dot + 1).toLowerCase()] ?? null) : null;
}
