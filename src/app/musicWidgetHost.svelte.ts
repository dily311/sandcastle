import type { AppState } from "./state.svelte";
import { handleWidgetAction, snapshotOf } from "./musicWidget";
import { createWidgetArt } from "./musicWidgetArt";
import { createWidgetQueue } from "./musicWidgetQueue";
import type SongActions from "./SongActions.svelte";
import { platformOf } from "./music";
import { showError } from "$/ui/notices.svelte";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";

type Host = ReturnType<typeof createHost>;
const hosts = new WeakMap<AppState, Host>();
let opened = $state(false);
export const musicWidgetOpen = () => opened;
export const musicWidgetAvailable = (app: AppState) => platformOf() === "windows" && !!app.frame.window && !app.transport.remote && !app.notify?.disguiseMode;
export function musicWidgetMenuItems(app: AppState): MenuItem[] {
	return musicWidgetAvailable(app) ? [{ label: t(musicWidgetOpen() ? "music.widgetClose" : "music.widgetOpen"), run: () => void toggleMusicWidget(app) }] : [];
}
export function connectMusicWidget(app: AppState, songs: () => SongActions | undefined = () => undefined) {
	const host = createHost(app, songs);
	hosts.set(app, host);
	return () => { hosts.delete(app); void host.close(); };
}
export function guardMusicWidget(app: AppState) {
	const identity = app.persona?.id ?? null;
	if (!musicWidgetAvailable(app) || hosts.get(app)?.changed(identity)) void hosts.get(app)?.close();
}
export async function toggleMusicWidget(app: AppState) {
	if (musicWidgetAvailable(app)) await hosts.get(app)?.toggle();
}
function createHost(app: AppState, songs: () => SongActions | undefined) {
	const art = createWidgetArt(app);
	const queue = createWidgetQueue(app, (track, operation) => {
		const round = seq;
		songs()?.runWidget(track, operation, () => round === seq && active && current());
	});
	const snapshot = () => {
		const view = snapshotOf(app.music, art.read());
		const { panel, full, allLocal } = queue.model();
		view.panel = panel;
		if (!app.music.manualCurrent && !app.music.manualQueue.length && allLocal && full.length) view.canPlay = true;
		return view;
	};
	let timer: ReturnType<typeof setInterval> | undefined;
	let releaseKeepAlive: (() => void) | undefined;
	let identity: string | null = null, active = false, busy = false, closing = false, exchanging = false, seq = 0;
	function keepAlive() {
		// Tauri documents WebLocks as a possible mitigation for Windows background timer
		// throttling. A lock is held only for the explicit detached-view lifetime.
		if (!navigator.locks) return;
		const abort = new AbortController();
		let release: (() => void) | undefined;
		releaseKeepAlive = () => { abort.abort(); release?.(); };
		void navigator.locks.request("sandcastle-music-widget", { signal: abort.signal }, () =>
			abort.signal.aborted ? undefined : new Promise<void>(done => (release = done)),
		).catch(() => {});
	}
	function clear() {
		releaseKeepAlive?.();
		releaseKeepAlive = undefined;
		art.reset();
		songs()?.cancelWidget();
		seq++;
		active = false;
		opened = false;
		if (timer !== undefined) clearInterval(timer);
		timer = undefined;
	}
	async function close() {
		if (closing) return;
		const wasActive = active || busy;
		clear();
		if (!wasActive) return;
		closing = true;
		try { await app.commands.musicWidgetSetOpenV1(false, null); } catch { /* The main can no longer operate this view. */ }
		finally { closing = false; }
	}
	function changed(next: string | null) { return (active || busy) && identity !== next; }
	const current = () => musicWidgetAvailable(app) && !changed(app.persona?.id ?? null);
	async function tick() {
		if (!active || exchanging) return;
		if (!current()) return void close();
		const round = seq;
		exchanging = true;
		try {
			const result = await app.commands.musicWidgetExchangeV1(snapshot());
			if (round !== seq || !active) return;
			if (!result.open) return clear();
			if (!current()) return void close();
			if (result.request && !queue.handle(result.request)) handleWidgetAction(app.music, result.request);
		} catch {
			if (round === seq) void close();
		} finally { exchanging = false; }
	}
	async function toggle() {
		if (busy || closing) return;
		if (active) return close();
		if (exchanging) return;
		if (!musicWidgetAvailable(app)) return;
		identity = app.persona?.id ?? null;
		const round = ++seq;
		busy = true;
		try {
			keepAlive();
			if (!app.music.tracks.length) void app.music.refresh();
			// A cached picture can arrive before the window. Never delay opening for slow disk.
			art.read();
			if (art.pending) {
				let timeout: ReturnType<typeof setTimeout> | undefined;
				await Promise.race([art.pending, new Promise<void>(done => { timeout = setTimeout(done, 150); })]);
				if (timeout !== undefined) clearTimeout(timeout);
			}
			if (round !== seq || !current()) { if (round === seq) clear(); return; }
			const made = await app.commands.musicWidgetSetOpenV1(true, snapshot());
			if (!made) { clear(); return; }
			if (round !== seq || !current()) {
				await app.commands.musicWidgetSetOpenV1(false, null);
				return;
			}
			active = true;
			opened = true;
			void tick();
			timer = setInterval(() => void tick(), 500);
		} catch (error) { clear(); showError(t("music.widget"), error); }
		finally { busy = false; }
	}
	return { toggle, close, changed };
}
