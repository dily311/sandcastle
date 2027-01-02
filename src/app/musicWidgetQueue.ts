import type { AppState } from "./state.svelte";
import type { PlayableItem, Repeat } from "./music.svelte";
import type { MusicTrackV1_Serialize as Track } from "$/lib/bindings";
import type { Action, Request } from "./musicWidget";
import type { Order } from "./music";
import { DEFAULT_MUSIC, ORDERS } from "./music";
import { creditsOf, itemOf } from "./music.svelte";
import { t } from "$/i18n/index.svelte";

export const MAX_WIDGET_ROWS = 250;
export const MAX_WIDGET_LISTS = 64;
export type SongOperation = "new_playlist" | "art_replace" | "art_place" | "art_reset" | "reveal";
export interface SongContext { memberships: number[]; resetArt: boolean }
export interface WidgetRow { art?: string | null; title: string; credits: string; selected: boolean; canPlay: boolean; context: SongContext | null }
export interface WidgetPanel {
	revision: string;
	listed: boolean; shuffle: boolean; repeat: Repeat; volume: number; muted: boolean; order: Order;
	manualActive: boolean; rows: WidgetRow[]; choices: string[]; chosen: number | null; playlists: string[]; current: SongContext | null;
}
export type SongIntent = (track: Track, operation: SongOperation) => void;
const plain = (s: string) => Array.from(s.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, "")).slice(0, 120).join("");
const same = (a: readonly PlayableItem[], b: readonly PlayableItem[]) => a.length === b.length && a.map(x => x.key).toSorted().join() === b.map(x => x.key).toSorted().join();
const isLocal = (item: PlayableItem) => item.source.kind === "local";

/** The private host mapping stays here. Only indices and short labels of local music leave the main window. */
export function createWidgetQueue(app: AppState, song: SongIntent) {
	const music = app.music;
	let revision = 0;
	// Arrays are immutable/raw snapshots of the music store. Rebuild the private
	// mapping only when the library, queue, recent keys, order or current track changes.
	let cache: { tracks: typeof music.tracks; lists: typeof music.playlists; queue: typeof music.manualQueue; recent: string; order: Order; current: string | null; value: ReturnType<typeof build> } | undefined;
	function model() {
		const tracks = music.tracks, lists = music.playlists, queue = music.manualQueue;
		const recent = music.recent.map(item => item.key).join("\0");
		const order = app.layout.player.order;
		const current = music.manualCurrent?.key ?? null;
		if (!cache || cache.tracks !== tracks || cache.lists !== lists || cache.queue !== queue || cache.recent !== recent || cache.order !== order || cache.current !== current) {
			cache = { tracks, lists, queue, recent, order, current, value: build() };
		}
		const controls = app.settings?.music ?? DEFAULT_MUSIC;
		return { ...cache.value, panel: { ...cache.value.panel, listed: app.layout.player.listed, shuffle: music.shuffle, repeat: music.repeat, volume: controls.volume, muted: controls.muted, manualActive: music.manualActive && !!cache.value.current } };
	}
	function build() {
		const local = music.tracks.filter(track => track.purpose !== "bgm" && track.source.kind !== "youtube");
		const localIds = new Map(local.map(track => [track.id, track]));
		const playable = local.filter(track => track.available).map(itemOf);
		const localLists = music.playlists.filter(list => list.purpose !== "bgm" && list.trackIds.every(id => localIds.has(id))).slice(0, MAX_WIDGET_LISTS);
		const actual = music.manualQueue;
		const allLocal = actual.every(isLocal);
		const full = actual.length ? actual : music.arranged(playable);
		const rows = full.filter(isLocal).slice(0, MAX_WIDGET_ROWS);
		const choices: { key: string; label: string; items: PlayableItem[] }[] = [];
		if (playable.length) choices.push({ key: "all", label: t("music.queueAll"), items: playable });
		const recent = music.recent.filter(isLocal);
		if (recent.length) choices.push({ key: "recent", label: t("music.recent"), items: recent });
		for (const list of localLists) {
			const items = list.trackIds.flatMap(id => { const track = localIds.get(id); return track?.available ? [itemOf(track)] : []; });
			if (items.length) choices.push({ key: list.id, label: list.name, items });
		}
		// Match the main player: named playlists win over identical all/recent queues.
		let chosen = actual.length ? choices.findIndex(x => x.key !== "all" && x.key !== "recent" && same(actual, x.items)) : choices.findIndex(x => x.key === "all");
		if (actual.length && chosen < 0) chosen = choices.findIndex(x => same(actual, x.items));
		if (actual.length && chosen < 0) { choices.unshift({ key: "now", label: t("music.queueNow"), items: [] }); chosen = 0; }
		const current = music.manualCurrent && isLocal(music.manualCurrent) ? music.manualCurrent : null;
		const trackOf = (item: PlayableItem | null) => item && item.source.kind === "local" ? localIds.get(item.source.trackId) : undefined;
		const contextOf = (item: PlayableItem | null): SongContext | null => {
			const track = trackOf(item);
			return track ? { memberships: localLists.flatMap((list, index) => list.trackIds.includes(track.id) ? [index] : []), resetArt: !!track.art } : null;
		};
		revision++;
		const controls = app.settings?.music ?? DEFAULT_MUSIC;
		const layout = app.layout.player;
		const panel: WidgetPanel = {
			revision: String(revision), listed: layout.listed, order: layout.order,
			shuffle: music.shuffle, repeat: music.repeat, volume: controls.volume, muted: controls.muted,
			manualActive: music.manualActive && !!current,
			rows: rows.map(item => ({ title: plain(item.title), credits: plain(creditsOf(item)), selected: current?.key === item.key, canPlay: allLocal, context: contextOf(item) })),
			choices: choices.map(x => plain(x.label)), chosen: chosen < 0 ? null : chosen, playlists: localLists.map(x => plain(x.name)), current: contextOf(current),
		};
		return { panel, choices, rows, full, current, allLocal, localLists, trackOf };
	}
	const patch = (values: Partial<typeof DEFAULT_MUSIC>) => app.change({ music: { ...(app.settings?.music ?? DEFAULT_MUSIC), ...values } });
	function handle(request: Request): boolean {
		const now = model();
		if (request.epoch !== String(music.switchGen)) return false;
		const action = request.action;
		if ("revision" in action && action.revision !== now.panel.revision) return false;
		const track = (row: number) => row === -1 ? now.trackOf(now.current) : Number.isInteger(row) && row >= 0 && row < now.rows.length ? now.trackOf(now.rows[row]) : undefined;
		switch (action.kind) {
			case "play": if (!music.manualCurrent && !music.manualQueue.length && now.full.length && now.allLocal) { void music.playItem(music.arranged(now.full)[0], now.full); return true; } break;
			case "set_volume": if (Number.isInteger(action.volume) && action.volume >= 0 && action.volume <= 100) { void patch({ volume: action.volume }); return true; } break;
			case "set_muted": void patch({ muted: action.muted }); return true;
			case "set_shuffle": music.shuffle = action.enabled; return true;
			case "set_repeat": if (["off", "all", "one"].includes(action.repeat)) { music.repeat = action.repeat; return true; } break;
			case "set_order": if (ORDERS.includes(action.order)) { app.layout.setPlayer({ order: action.order }); music.rearrange(); return true; } break;
			case "set_listed": app.layout.setPlayer({ listed: action.enabled }); return true;
			case "stop": if (now.panel.manualActive) { void music.stop(); return true; } break;
			case "add_files": void music.pickFiles(); return true;
			case "manage": app.router.go({ page: "settings", tab: "music", item: "tracks" }); return true;
			case "choose_queue": {
				const choice = Number.isInteger(action.index) ? now.choices[action.index] : undefined;
				if (!choice || !choice.items.length) return false;
				const first = choice.key === "recent" ? choice.items[0] : music.arranged(choice.items)[0];
				void music.playItem(first, choice.items); return true;
			}
			case "play_row": {
				const row = Number.isInteger(action.index) ? now.rows[action.index] : undefined;
				if (!row || !now.allLocal || !now.panel.rows[action.index].canPlay) return false;
				void music.playItem(row, now.full); return true;
			}
			case "add_to_playlist": {
				const item = track(action.row);
				const list = Number.isInteger(action.playlist) ? now.localLists[action.playlist] : undefined;
				if (!item || !list || list.trackIds.includes(item.id)) return false;
				void music.upsertPlaylist(list.id, list.name, [...list.trackIds, item.id]); return true;
			}
			case "song_context": {
				const item = track(action.row);
				if (!item || !["new_playlist", "art_replace", "art_place", "art_reset", "reveal"].includes(action.operation)) return false;
				if (action.operation === "art_reset" && !item.art) return false;
				song(item, action.operation); return true;
			}
		}
		return false;
	}
	return { model, handle };
}
