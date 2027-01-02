import { parse } from "$/app/people";
import { bgmConfigOf, extractBgmDirectives, mimeOf, normalizeBgmLabel, overrideKey, parseYoutubeUrl, validVideo } from "$/app/music";
import type {
	IpcErrorV1,
	MusicFolderV1_Serialize as Folder,
	MusicYtBoundsV1 as Bounds,
	MusicLibraryV1_Serialize as Library,
	MusicTrackV1_Serialize as Track,
	StoryActiveBgmResultV1_Serialize as ActiveBgm,
	commands,
} from "$/lib/bindings";

type MusicCommands = Pick<
	typeof commands,
	| "storyActiveBgmV1"
	| "musicLibraryGetV1"
	| "musicSettingsGetV1"
	| "musicSettingsSetV1"
	| "musicPickFolderV1"
	| "musicPickFilesV1"
	| "musicBgmPickFilesV1"
	| "musicBgmAdoptV1"
	| "musicBgmPlaylistUpsertV1"
	| "musicFolderRemoveV1"
	| "musicFolderRescanV1"
	| "musicFolderScanCancelV1"
	| "musicTrackAddLocalV1"
	| "musicTrackAddYoutubeV1"
	| "musicTrackUpdateV1"
	| "musicTagsReadV1"
	| "musicTrackArtV1"
	| "musicTrackArtSetV1"
	| "musicRevealTrackV1"
	| "musicTrackRemoveV1"
	| "musicPlaylistUpsertV1"
	| "musicPlaylistRemoveV1"
	| "musicCueOverrideSetV1"
	| "musicDefaultOverrideSetV1"
	| "musicPruneMissingV1"
	| "musicStreamTokenV1"
	| "musicStreamTokenCheckV1"
	| "musicStreamTokenRevokeV1"
	| "musicYtBridgeUrlV1"
	| "musicYtOpenV1"
	| "musicYtControlV1"
	| "musicYtCloseV1"
	| "musicOpenYoutubeExternalV1"
>;

const fail = (code: string, message = code): IpcErrorV1 => ({ code, message, retryable: false });
const validBounds = ({ x, y, width, height }: Bounds) =>
	[x, y, width, height].every(Number.isInteger) && Math.abs(x) <= 16384 && Math.abs(y) <= 16384 && width >= 200 && width <= 16384 && height >= 200 && height <= 16384;
const now = () => Date.now().toString();
const hex = () => Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, "0")).join("");
const text = (value: string, max: number, min = 1) => [...value].length >= min && [...value].length <= max && !/\p{Cc}/u.test(value);

/** The music of this device, kept in memory for the preview and tests. Settings live with the app settings, as on a device. */
export function createMusicMockHandlers(app: () => Pick<typeof commands, "appSettingsGetV1" | "appSettingsSetV1" | "storyListV1" | "storyTimelinePageV1">): MusicCommands {
	const library: Library = { version: 1, folders: [], tracks: [], playlists: [], localDefaultOverrides: {}, localCueOverrides: {} };
	const tokens = new Map<string, string>();
	let ytActive: number | null = null;

	const track = (id: string) => library.tracks.find(t => t.id === id) ?? (() => { throw fail("MUSIC_NOT_FOUND"); })();
	const consent = async () => {
		if (!(await app().appSettingsGetV1()).music.allowYoutubeEmbed) throw fail("MUSIC_YT_CONSENT_REQUIRED");
	};
	function addTrack(source: Track["source"], title: string, purpose: Track["purpose"] = "music"): Track {
		const made: Track = { id: crypto.randomUUID(), purpose, title, artist: "", album: null, art: null, tags: [], source, available: true, addedAtMs: now() };
		library.tracks.push(made);
		return structuredClone(made);
	}
	function addFolder(path: string, recursive: boolean): Folder {
		if (!path.trim()) throw fail("VALIDATION_ERROR");
		const name = path.split(/[\\/]/).filter(Boolean).pop() ?? path;
		const made: Folder = { id: crypto.randomUUID(), name, kind: "desktop_path", pathOrUri: path, recursive, addedAtMs: now(), lastScannedAtMs: null };
		library.folders.push(made);
		return structuredClone(made);
	}
	function forgetTrack(id: string) {
		library.tracks = library.tracks.filter(t => t.id !== id);
		for (const list of library.playlists) list.trackIds = list.trackIds.filter(t => t !== id);
		for (const map of [library.localDefaultOverrides, library.localCueOverrides]) for (const [key, value] of Object.entries(map)) if (value === id) delete map[key];
		for (const [token, owner] of tokens) if (owner === id) tokens.delete(token);
	}

	return {
		storyActiveBgmV1: async ({ storyId, expectedVisibilityEpoch = null, expectedRestoreGeneration = null, gameEnabled, anchor, previewPlace }) => {
			const story = (await app().storyListV1(false)).find(s => s.id === storyId);
			if (!story) throw fail("NOT_FOUND");
			const { visibilityEpoch, restoreGeneration } = story;
			if (visibilityEpoch == null || restoreGeneration == null ||
				(expectedVisibilityEpoch !== null && expectedVisibilityEpoch !== visibilityEpoch) ||
				(expectedRestoreGeneration !== null && expectedRestoreGeneration !== restoreGeneration)) throw fail("STALE_VISIBILITY_EPOCH");
			const config = bgmConfigOf(story);
			const base: ActiveBgm = {
				kind: "disabled", label: null, normalizedLabel: null, trackId: null, playlistId: null, fallback: null,
				lastSceneUid: null, lastSceneRev: null,
				visibilityEpoch, restoreGeneration,
				bgmContextFingerprint: "", anchorMatched: true,
			};
			if (gameEnabled) {
				const { placeBgmCues, placeAliases } = (parse(story.metaJson).game ?? {}) as { placeBgmCues?: Record<string, string>; placeAliases?: Record<string, string> };
				const label = previewPlace && placeBgmCues?.[placeAliases?.[previewPlace] ?? previewPlace];
				const cue = config.enabled && label ? config.cues.find(c => normalizeBgmLabel(c.label) === normalizeBgmLabel(label)) : undefined;
				if (cue) return { ...base, kind: "cue", label: cue.label, normalizedLabel: normalizeBgmLabel(cue.label), trackId: cue.trackId, fallback: cue.fallback, bgmContextFingerprint: `place:${previewPlace}` };
			}
			let beforeSeq = anchor ? (BigInt(anchor.seq) + 1n).toString() : undefined;
			do {
				const page = await app().storyTimelinePageV1({ storyId, channel: "scene", limit: 500, beforeSeq });
				for (const event of page.events.reverse()) {
					if (event.kind !== "assistant" || event.deleted || event.purged || parse(event.metaJson).literalDraft === true) continue;
					base.lastSceneUid ??= event.uid;
					base.lastSceneRev ??= event.rev;
					base.bgmContextFingerprint ||= `${event.uid}:${event.rev}`;
					if (!config.enabled || !config.autoSwitch) break;
					for (const directive of extractBgmDirectives(event.body).reverse()) {
						if (directive.kind === "stop") return { ...base, kind: "stop" };
						const wanted = normalizeBgmLabel(directive.label);
						const cue = config.cues.find(c => normalizeBgmLabel(c.label) === wanted);
						if (cue) return { ...base, kind: "cue", label: cue.label, normalizedLabel: wanted, trackId: cue.trackId, fallback: cue.fallback };
					}
				}
				beforeSeq = page.hasMore ? page.nextBeforeSeq ?? undefined : undefined;
			} while (beforeSeq && (!base.lastSceneUid || (config.enabled && config.autoSwitch)));
			if (!config.enabled) return base;
			const { defaultTrackId, defaultPlaylistId, defaultFallback } = config;
			if (!defaultTrackId && !defaultPlaylistId && !defaultFallback) return { ...base, kind: "none" };
			return { ...base, kind: "default", trackId: defaultTrackId, playlistId: defaultPlaylistId, fallback: defaultFallback };
		},
		musicLibraryGetV1: async () => structuredClone(library),
		musicSettingsGetV1: async () => (await app().appSettingsGetV1()).music,
		musicSettingsSetV1: async music => {
			const before = (await app().appSettingsGetV1()).music;
			const saved = (await app().appSettingsSetV1({ music })).music;
			if (before.allowYoutubeEmbed && !saved.allowYoutubeEmbed) ytActive = null;
			return saved;
		},
		musicPickFolderV1: async recursive => addFolder("C:\\Music\\Preview", recursive),
		musicPickFilesV1: async () => [addTrack({ kind: "local_file", parentDir: "C:\\Music", fileName: "preview.mp3" }, "preview")],
		musicBgmPickFilesV1: async () => {
			const storedName = `${"0".repeat(64)}.wav`;
			const existing = library.tracks.find(t => t.source.kind === "owned_bgm" && t.source.storedName === storedName);
			return [existing ? structuredClone(existing) : addTrack({ kind: "owned_bgm", fileName: "preview-bgm.wav", storedName }, "preview-bgm", "bgm")];
		},
		musicBgmAdoptV1: async (trackIds, playlistIds) => {
			const ids = new Set(trackIds);
			for (const p of library.playlists) if (playlistIds.includes(p.id)) {
				if (p.purpose === "music") p.purpose = "both";
				for (const id of p.trackIds) ids.add(id);
			}
			for (const t of library.tracks) if (ids.has(t.id) && t.purpose === "music") t.purpose = "both";
			return structuredClone(library);
		},
		musicBgmPlaylistUpsertV1: async (playlistId, name, trackIds) => {
			if (!text(name, 120) || trackIds.length > 500 || !trackIds.every(id => library.tracks.some(t => t.id === id && t.purpose !== "music"))) throw fail("VALIDATION_ERROR");
			const existing = playlistId ? library.playlists.find(p => p.id === playlistId && p.purpose === "bgm") : undefined;
			if (playlistId && !existing) throw fail("MUSIC_NOT_FOUND");
			const list = existing ?? { id: crypto.randomUUID(), purpose: "bgm" as const, name, trackIds: [], createdAtMs: now(), updatedAtMs: now() };
			Object.assign(list, { name, trackIds: [...trackIds], updatedAtMs: now() });
			if (!existing) library.playlists.push(list);
			return structuredClone(list);
		},
		musicFolderRemoveV1: async folderId => {
			if (!library.folders.some(f => f.id === folderId)) throw fail("MUSIC_NOT_FOUND");
			library.folders = library.folders.filter(f => f.id !== folderId);
			for (const t of library.tracks.filter(t => t.source.kind === "local_folder_file" && t.source.folderId === folderId)) forgetTrack(t.id);
			return null;
		},
		musicFolderRescanV1: async folderId => {
			const folder = library.folders.find(f => f.id === folderId);
			if (!folder) throw fail("MUSIC_NOT_FOUND");
			for (const fileName of ["first.mp3", "second.ogg"]) {
				if (!library.tracks.some(t => t.source.kind === "local_folder_file" && t.source.folderId === folderId && t.source.fileName === fileName)) {
					addTrack({ kind: "local_folder_file", folderId, relSegments: [], fileName }, fileName.replace(/\.[^.]+$/, ""));
				}
			}
			folder.lastScannedAtMs = now();
			return structuredClone(library);
		},
		musicFolderScanCancelV1: async () => null,
		musicTrackAddLocalV1: async path => {
			const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
			const fileName = path.slice(cut + 1);
			if (cut <= 0 || !mimeOf(fileName)) throw fail("VALIDATION_ERROR");
			return addTrack({ kind: "local_file", parentDir: path.slice(0, cut), fileName }, fileName.replace(/\.[^.]+$/, ""));
		},
		musicTrackAddYoutubeV1: async (url, title) => {
			const parsed = parseYoutubeUrl(url);
			if (!parsed || (title !== null && !text(title, 120))) throw fail("VALIDATION_ERROR");
			return addTrack({ kind: "youtube", videoId: parsed.videoId, startSeconds: parsed.startSeconds, originalUrl: url }, title?.trim() || `YouTube ${parsed.videoId}`);
		},
		musicTagsReadV1: async () => {
			for (const t of library.tracks) if (t.source.kind !== "youtube") t.album ??= t.source.kind === "local_folder_file" ? "빗소리 모음" : "";
			return structuredClone(library);
		},
		musicTrackArtV1: async trackId => (track(trackId), null),
		musicTrackArtSetV1: async (trackId, art) => {
			const found = track(trackId);
			if (art && (art.x > 100 || art.y > 100 || art.zoom < 100 || art.zoom > 300 || (art.blobSha256 && !/^[0-9a-f]{64}$/.test(art.blobSha256)))) throw fail("VALIDATION_ERROR");
			found.art = art && { ...art, blobSha256: art.blobSha256 ?? null };
			return structuredClone(found);
		},
		musicTrackUpdateV1: async (trackId, title, artist, album, tags) => {
			const found = track(trackId);
			if (!text(title, 120) || !text(artist, 120, 0) || !text(album, 120, 0) || tags.length > 16 || !tags.every(tag => text(tag, 32))) throw fail("VALIDATION_ERROR");
			Object.assign(found, { title, artist, album, tags: [...tags] });
			return structuredClone(found);
		},
		musicRevealTrackV1: async trackId => {
			const found = track(trackId);
			if (found.source.kind !== "local_file" && found.source.kind !== "local_folder_file") throw fail("VALIDATION_ERROR");
			if (!found.available) throw fail("MUSIC_NOT_FOUND");
			return null;
		},
		musicTrackRemoveV1: async trackId => {
			track(trackId);
			forgetTrack(trackId);
			return null;
		},
		musicPlaylistUpsertV1: async (playlistId, name, trackIds) => {
			if (!text(name, 120) || trackIds.length > 500 || !trackIds.every(id => library.tracks.some(t => t.id === id && t.purpose !== "bgm"))) throw fail("VALIDATION_ERROR");
			const existing = playlistId ? library.playlists.find(p => p.id === playlistId && p.purpose !== "bgm") : undefined;
			if (playlistId && !existing) throw fail("MUSIC_NOT_FOUND");
			const list = existing ?? { id: crypto.randomUUID(), purpose: "music" as const, name, trackIds: [], createdAtMs: now(), updatedAtMs: now() };
			Object.assign(list, { name, trackIds: [...trackIds], updatedAtMs: now() });
			if (!existing) library.playlists.push(list);
			return structuredClone(list);
		},
		musicPlaylistRemoveV1: async playlistId => {
			if (!library.playlists.some(p => p.id === playlistId)) throw fail("MUSIC_NOT_FOUND");
			library.playlists = library.playlists.filter(p => p.id !== playlistId);
			return null;
		},
		musicCueOverrideSetV1: async (dbId, storyId, label, trackId) => {
			const normalized = normalizeBgmLabel(label);
			if (!normalized || ["off", "none", "stop"].includes(normalized) || !dbId || !storyId) throw fail("VALIDATION_ERROR");
			const key = overrideKey(dbId, storyId, normalized);
			if (trackId) { const found = track(trackId); if (found.purpose === "music") found.purpose = "both"; library.localCueOverrides[key] = found.id; }
			else delete library.localCueOverrides[key];
			return null;
		},
		musicDefaultOverrideSetV1: async (dbId, storyId, trackId) => {
			if (!dbId || !storyId) throw fail("VALIDATION_ERROR");
			const key = overrideKey(dbId, storyId);
			if (trackId) { const found = track(trackId); if (found.purpose === "music") found.purpose = "both"; library.localDefaultOverrides[key] = found.id; }
			else delete library.localDefaultOverrides[key];
			return null;
		},
		musicPruneMissingV1: async () => {
			for (const t of library.tracks.filter(t => !t.available)) forgetTrack(t.id);
			return null;
		},
		musicStreamTokenV1: async trackId => {
			const found = track(trackId);
			if (found.source.kind === "youtube" || !found.available) throw fail("MUSIC_NOT_FOUND");
			const token = hex();
			tokens.set(token, trackId);
			return token;
		},
		musicStreamTokenCheckV1: async token => (tokens.has(token) ? "valid" : "expired"),
		musicStreamTokenRevokeV1: async token => {
			tokens.delete(token);
			return null;
		},
		musicYtBridgeUrlV1: async () => {
			await consent();
			return `http://127.0.0.1:43219/p/${hex()}#${hex()}`;
		},
		musicYtOpenV1: async input => {
			await consent();
			if (!validVideo(input.videoId, input.startSeconds ?? null) || !validBounds(input.bounds)) throw fail("VALIDATION_ERROR");
			ytActive = input.playGen;
			return null;
		},
		musicYtControlV1: async ({ action, playGen }) => {
			await consent();
			if (action.kind === "bounds") {
				if (!validBounds(action.value)) throw fail("VALIDATION_ERROR");
				if (playGen !== ytActive) throw fail("MUSIC_ANDROID_ERROR");
			}
			return null;
		},
		musicYtCloseV1: async playGen => {
			if (playGen === null || playGen === ytActive) ytActive = null;
			return null;
		},
		musicOpenYoutubeExternalV1: async (videoId, startSeconds) => {
			if (!validVideo(videoId, startSeconds)) throw fail("VALIDATION_ERROR");
			return null;
		},
	};
}
