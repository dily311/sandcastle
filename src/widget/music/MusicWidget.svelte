<script lang="ts">
	import { onMount } from "svelte";
	import { commands } from "$/lib/bindings";
	import type { Snapshot, Action } from "$/app/musicWidget";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Range from "$/ui/Range.svelte";
	import { t } from "$/i18n/index.svelte";
	import { formatDuration } from "$/app/music";
	let view = $state.raw<Snapshot | null>(null);
	let busy = $state(false);
	let alwaysOnTop = $state(false);
	let menu = $state<Menu>();
	let received = 0;
	let pinRevision = 0;
	async function poll() {
		const revision = pinRevision;
		try {
			const result = await commands.musicWidgetPollV1();
			if (revision === pinRevision && !busy) alwaysOnTop = result.alwaysOnTop;
			const next = result.snapshot;
			if (next) { view = { ...next, position: next.position ?? 0, duration: next.duration ?? 0, canSeek: next.canSeek && next.duration !== null }; received = performance.now(); } else view = null;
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
	<div class="head">
		<div class="words"><b>{view?.title || t("music.widgetIdle")}</b><small>{view?.artist || (view ? t("music.widgetManual") : t("music.widgetDisconnected"))}</small></div>
	</div>
	<div class="controls">
		<Button disabled={busy || !view?.canSkip} onclick={() => send({ kind: "previous" })}><Icon name="prevTrack" small />{t("music.previous")}</Button>
		<Button disabled={busy || (!view?.canPlay && !view?.canPause)} onclick={() => send({ kind: view?.canPause ? "pause" : "play" })}><Icon name={view?.canPause ? "pause" : "play"} small />{t(view?.canPause ? "music.pause" : "music.play")}</Button>
		<Button disabled={busy || !view?.canSkip} onclick={() => send({ kind: "next" })}><Icon name="nextTrack" small />{t("music.next")}</Button>
	</div>
	<div class="seek">
		<small>{formatDuration(view?.position ?? 0)}</small>
		<Range label={t("music.seek")} value={view?.position ?? 0} max={view?.duration || 1} disabled={busy || !view?.canSeek} onchange={seconds => send({ kind: "seek", seconds })} />
		<small>{formatDuration(view?.duration ?? 0)}</small>
	</div>
	<Menu bind:this={menu} unseen label={t("music.widget")} items={[{ label: t(alwaysOnTop ? "music.widgetNotAlwaysOnTop" : "music.widgetAlwaysOnTop"), disabled: busy, run: () => void send({ kind: "set_always_on_top", enabled: !alwaysOnTop }) }, { label: t("music.widgetClose"), separated: true, disabled: busy, run: () => void send({ kind: "close" }) }]} />
</main>
<style>
	main {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		background: var(--color-main);
		color: var(--color-text);
	}
	.head, .controls, .seek {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.head { justify-content: space-between; }
	.words { display: flex; flex-direction: column; min-width: 0; }
	.words > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	small { color: var(--color-text-soft); font: var(--text-caption); }
</style>
