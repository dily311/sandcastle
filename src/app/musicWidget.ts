/** Metadata only; no track IDs, filenames, paths, blob references or URLs cross this boundary. */
export interface Snapshot {
	epoch: string; title: string; artist: string; status: "idle" | "playing" | "paused";
	position: number; duration: number; canPlay: boolean; canPause: boolean; canSkip: boolean; canSeek: boolean;
}
export type Action = { kind: "play" } | { kind: "pause" } | { kind: "previous" } | { kind: "next" } | { kind: "close" } | { kind: "set_always_on_top"; enabled: boolean } | { kind: "seek"; seconds: number | null };
export interface Request { epoch: string; action: Action }
interface Player {
	origin: string | null; current: { title: string; artist: string; source: { kind: string } } | null;
	queue: readonly { source: { kind: string } }[]; statusKind: string; playing: boolean; buffering: boolean;
	currentTime: number; duration: number; switchGen: number;
	pause(): unknown; resume(): unknown; previous(): unknown; next(): unknown; seek(seconds: number): unknown;
}
const bounded = (n: number) => Number.isFinite(n) ? Math.max(0, Math.min(n, 86400)) : 0;
const text = (s: string) => Array.from(s.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, "")).slice(0, 120).join("");
export function snapshotOf(player: Player): Snapshot {
	const epoch = String(player.switchGen);
	const local = player.origin === "manual" && player.current?.source.kind === "local";
	if (!local || !player.current) return { epoch, title: "", artist: "", status: "idle", position: 0, duration: 0, canPlay: false, canPause: false, canSkip: false, canSeek: false };
	const duration = bounded(player.duration);
	const playing = player.playing || player.buffering;
	const paused = player.statusKind === "paused";
	return {
		epoch, title: text(player.current.title), artist: text(player.current.artist), status: playing ? "playing" : paused ? "paused" : "idle",
		position: Math.min(bounded(player.currentTime), duration), duration,
		canPlay: paused && !playing, canPause: playing, canSkip: player.queue.length > 1 && player.queue.every(x => x.source.kind === "local"),
		canSeek: duration > 0 && (playing || paused),
	};
}
/** The current main-player snapshot, not data from the widget, authorizes each action. */
export function handleWidgetAction(player: Player, request: Request): boolean {
	const state = snapshotOf(player);
	if (request.epoch !== state.epoch) return false;
	const action = request.action;
	switch (action.kind) {
		case "play": if (state.canPlay) { void player.resume(); return true; } break;
		case "pause": if (state.canPause) { void player.pause(); return true; } break;
		case "previous": if (state.canSkip) { void player.previous(); return true; } break;
		case "next": if (state.canSkip) { void player.next(); return true; } break;
		case "seek": if (state.canSeek && typeof action.seconds === "number" && Number.isFinite(action.seconds) && action.seconds >= 0 && action.seconds <= state.duration) { player.seek(action.seconds); return true; } break;
	}
	return false;
}
