/** User-selected local metadata only. Artwork is a bounded, rendered JPEG; never share paths, IDs, blob references, URLs or media. */
import { THEMES } from "$/lib/design/themes";
import { language } from "$/i18n/index.svelte";
import type { WidgetPanel, SongOperation } from "./musicWidgetQueue";
import type { Repeat } from "./music.svelte";
import type { Order } from "./music";

export interface Snapshot {
	epoch: string; title: string; artist: string; status: "idle" | "playing" | "paused";
	position: number; duration: number; canPlay: boolean; canPause: boolean; canSkip: boolean; canSeek: boolean;
	art: string | null; theme: string; language: string; panel: WidgetPanel | null;
}
export type Action = { kind: "set_mini"; enabled: boolean } | { kind: "visible_rows"; revision: string; indices: number[] } | { kind: "play" } | { kind: "pause" } | { kind: "previous" } | { kind: "next" } | { kind: "close" } | { kind: "drag" } | { kind: "set_always_on_top"; enabled: boolean } | { kind: "seek"; seconds: number | null }
	| { kind: "set_volume"; volume: number } | { kind: "set_muted"; muted: boolean } | { kind: "set_shuffle"; enabled: boolean } | { kind: "set_repeat"; repeat: Repeat } | { kind: "set_order"; order: Order } | { kind: "set_listed"; enabled: boolean }
	| { kind: "stop" } | { kind: "add_files" } | { kind: "manage" } | { kind: "choose_queue"; revision: string; index: number } | { kind: "play_row"; revision: string; index: number }
	| { kind: "add_to_playlist"; revision: string; row: number; playlist: number } | { kind: "song_context"; revision: string; row: number; operation: SongOperation };
export interface Request { epoch: string; action: Action }
interface Player {
	manualCurrent: { title: string; artist: string; album?: string; source: { kind: string } } | null;
	manualQueue: readonly { source: { kind: string } }[]; manualStatusKind: string; manualPlaying: boolean;
	currentTime: number; duration: number; switchGen: number;
	toggleManual(): unknown; previousManual(): unknown; nextManual(): unknown; seek(seconds: number): unknown;
}
const bounded = (n: number) => Number.isFinite(n) ? Math.max(0, Math.min(n, 86400)) : 0;
const text = (s: string) => Array.from(s.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, "")).slice(0, 120).join("");
/** Never pass arbitrary theme CSS or a user-defined theme identifier into the detached window. */
export function widgetTheme(value: string = ""): string {
	return THEMES.some(one => value === one.id || (value === one.id + "-dark" && (one.modes as readonly string[]).includes("dark"))) ? value : value.endsWith("-dark") ? "butter-dark" : "butter";
}
export const WIDGET_ART_MAX = 128 * 1024;
export const widgetArt = (s: string | null) => s && s.length <= WIDGET_ART_MAX && /^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/.test(s) ? s : null;
export function snapshotOf(player: Player, art: string | null = null): Snapshot {
	const epoch = String(player.switchGen);
	const theme = widgetTheme(typeof document === "undefined" ? "" : document.documentElement.dataset.theme);
	const appearance = { theme, language: language(), panel: null };
	const item = player.manualCurrent;
	const localQueue = player.manualQueue.length > 0 && player.manualQueue.every(x => x.source.kind === "local");
	const local = item?.source.kind === "local";
	if (!local || !item) {
		const retained = !item && localQueue;
		return { epoch, ...appearance, title: "", artist: "", art: null, status: "idle", position: 0, duration: 0, canPlay: retained, canPause: false, canSkip: retained && player.manualQueue.length > 1, canSeek: false };
	}
	const duration = bounded(player.duration);
	const playing = player.manualPlaying;
	const paused = player.manualStatusKind === "paused";
	return {
		epoch, ...appearance, title: text(item.title), artist: text([item.artist, item.album].filter(Boolean).join(" · ")), art: widgetArt(art),
		status: playing ? "playing" : paused ? "paused" : "idle",
		position: Math.min(bounded(player.currentTime), duration), duration,
		canPlay: !playing, canPause: playing, canSkip: localQueue && player.manualQueue.length > 1,
		canSeek: duration > 0 && (playing || paused),
	};
}
/** The current main-player snapshot, not data from the widget, authorizes each action. */
export function handleWidgetAction(player: Player, request: Request): boolean {
	const state = snapshotOf(player);
	if (request.epoch !== state.epoch) return false;
	const action = request.action;
	switch (action.kind) {
		case "play": if (state.canPlay) { void player.toggleManual(); return true; } break;
		case "pause": if (state.canPause) { void player.toggleManual(); return true; } break;
		case "previous": if (state.canSkip) { void player.previousManual(); return true; } break;
		case "next": if (state.canSkip) { void player.nextManual(); return true; } break;
		case "seek": if (state.canSeek && typeof action.seconds === "number" && Number.isFinite(action.seconds) && action.seconds >= 0 && action.seconds <= state.duration) { player.seek(action.seconds); return true; } break;
	}
	return false;
}
