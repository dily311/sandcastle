import type { AppState } from "./state.svelte";
import { handleWidgetAction, snapshotOf } from "./musicWidget";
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
export function connectMusicWidget(app: AppState) {
	const host = createHost(app);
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
function createHost(app: AppState) {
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
		try { await app.commands.musicWidgetSetOpenV1(false); } catch { /* The main can no longer operate this view. */ }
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
			const result = await app.commands.musicWidgetExchangeV1(snapshotOf(app.music));
			if (round !== seq || !active) return;
			if (!result.open) return clear();
			if (!current()) return void close();
			if (result.request) handleWidgetAction(app.music, result.request);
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
			const made = await app.commands.musicWidgetSetOpenV1(true);
			if (!made) return;
			if (round !== seq || !current()) {
				await app.commands.musicWidgetSetOpenV1(false);
				return;
			}
			active = true;
			opened = true;
			keepAlive();
			void tick();
			timer = setInterval(() => void tick(), 500);
		} catch (error) { showError(t("music.widget"), error); }
		finally { busy = false; }
	}
	return { toggle, close, changed };
}
