<script lang="ts">
	import { onMount } from "svelte";
	import { commands } from "$/lib/bindings";
	import type { Snapshot, Action } from "$/app/musicWidget";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Range from "$/ui/Range.svelte";
	import { t } from "$/i18n/index.svelte";
	import { formatDuration } from "$/app/music";
	let view = $state.raw<Snapshot | null>(null);
	let busy = $state(false);
	let received = 0;
	async function poll() {
		try { const next = await commands.musicWidgetPollV1(); if (next) { view = { ...next, position: next.position ?? 0, duration: next.duration ?? 0, canSeek: next.canSeek && next.duration !== null }; received = performance.now(); } else view = null; }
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
		if (busy || (action.kind !== "close" && !view)) return;
		busy = true;
		try { await commands.musicWidgetActionV1({ epoch: view?.epoch ?? "", action }); }
		catch { view = null; }
		finally { busy = false; }
	}
</script>
<main>
	<div class="head">
		<div class="words"><b>{view?.title || t("music.widgetIdle")}</b><small>{view?.artist || (view ? t("music.widgetManual") : t("music.widgetDisconnected"))}</small></div>
		<Button onclick={() => send({ kind: "close" })}><Icon name="close" small />{t("common.close")}</Button>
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
