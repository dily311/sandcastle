<script lang="ts">
	import { onMount } from "svelte";
	import { commands } from "$/lib/bindings";
	import { widgetArt, widgetTheme, type Snapshot, type Action } from "$/app/musicWidget";
	import AlbumArtFace from "$/ui/AlbumArtFace.svelte";
	import MusicTitle from "$/ui/MusicTitle.svelte";
	import MusicTransport from "$/ui/MusicTransport.svelte";
	import MusicSeek from "$/ui/MusicSeek.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { setLanguage, t } from "$/i18n/index.svelte";
	import { ensureThemeLoaded } from "$/lib/design/themes/load";
	let view = $state.raw<Snapshot | null>(null);
	let busy = $state(false);
	let alwaysOnTop = $state(false);
	let menu = $state<Menu>();
	let received = 0;
	let pinRevision = 0;
	let shownTheme = "";
	function appearance(next: Snapshot) {
		const theme = widgetTheme(next.theme);
		if (next.language) setLanguage(next.language);
		if (theme === shownTheme) return;
		shownTheme = theme;
		void ensureThemeLoaded(theme).then(() => { if (theme === shownTheme) document.documentElement.dataset.theme = theme; }).catch(() => {});
	}
	async function poll() {
		const revision = pinRevision;
		try {
			const result = await commands.musicWidgetPollV1();
			if (revision === pinRevision && !busy) alwaysOnTop = result.alwaysOnTop;
			const next = result.snapshot;
			if (next) {
				const clean: Snapshot = { ...next, art: widgetArt(next.art ?? null), position: next.position ?? 0, duration: next.duration ?? 0, canSeek: next.canSeek && next.duration !== null };
				view = clean;
				appearance(clean);
				received = performance.now();
			} else view = null;
		}
		catch { view = null; }
	}
	onMount(() => {
		let polling = false;
		const refresh = () => {
			if (polling) return;
			polling = true;
			void poll().finally(() => { polling = false; });
		};
		const timer = setInterval(() => {
			if (performance.now() - received > 3000) view = null;
			refresh();
		}, 500);
		refresh();
		return () => clearInterval(timer);
	});
	async function send(action: Action) {
		const windowAction = action.kind === "close" || action.kind === "set_always_on_top";
		if (busy || (!windowAction && !view)) return;
		busy = true;
		if (action.kind === "set_always_on_top") pinRevision++;
		try {
			const accepted = await commands.musicWidgetActionV1({ epoch: windowAction ? "" : view?.epoch ?? "", action });
			if (accepted && action.kind === "set_always_on_top") alwaysOnTop = action.enabled;
		}
		catch { view = null; }
		finally { if (action.kind === "set_always_on_top") pinRevision++; busy = false; }
	}
</script>
<svelte:window onkeydown={e => menu?.onContextKey(e)} />
<main oncontextmenu={e => menu?.onContext(e)}>
	<div class="cover"><AlbumArtFace url={view?.art ?? null} large /></div>
	<div class="body">
		<MusicTitle title={view ? view.title : t("music.widgetIdle")} credits={view ? view.artist : t("music.widgetDisconnected")} />
		<MusicTransport compact playing={!!view?.canPause} canPlay={!busy && !!(view?.canPlay || view?.canPause)} canSkip={!busy && !!view?.canSkip} onplay={() => send({ kind: view?.canPause ? "pause" : "play" })} onprevious={() => send({ kind: "previous" })} onnext={() => send({ kind: "next" })} />
		<MusicSeek time={view?.position ?? 0} duration={view?.duration ?? 0} disabled={busy || !view?.canSeek} onseek={seconds => send({ kind: "seek", seconds })} />
	</div>
	<Menu bind:this={menu} unseen label={t("music.widget")} items={[{ label: t(alwaysOnTop ? "music.widgetNotAlwaysOnTop" : "music.widgetAlwaysOnTop"), disabled: busy, run: () => void send({ kind: "set_always_on_top", enabled: !alwaysOnTop }) }, { label: t("music.widgetClose"), separated: true, disabled: busy, run: () => void send({ kind: "close" }) }]} />
</main>
<style>
	main {
		display: flex;
		flex-direction: column;
		height: 100vh;
		overflow-y: auto;
		background: var(--color-popover);
		color: var(--color-text);
	}
	.cover {
		flex: none;
		overflow: hidden;
	}
	.cover > :global(.art) {
		height: var(--width-popover);
		aspect-ratio: auto;
	}
	.body {
		flex: none;
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-16);
	}
</style>