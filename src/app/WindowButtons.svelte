<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";

	/** While the settings lie over the app, one pair is only `seen`, dimmed behind them, and an unseen one of the settings is `pressed`. */
	let { only }: { only?: "seen" | "pressed" } = $props();
	const { frame } = useApp();
</script>

{#if frame.window && !frame.framed}
	<div class="buttons" class:pressed={only === "pressed"} aria-hidden={only === "seen" || undefined} role="group" aria-label={t("window.buttons")}>
		<button type="button" class="sc-press sc-press-inset" aria-label={t("window.minimize")} title={t("window.minimize")} onclick={() => frame.window?.minimize()}><Icon name="minimize" small /></button>
		<button type="button" class="sc-press sc-press-inset" aria-label={t(frame.maximized ? "window.restore" : "window.maximize")} title={t(frame.maximized ? "window.restore" : "window.maximize")} onclick={() => frame.window?.toggleMaximize()}><Icon name={frame.maximized ? "restore" : "maximize"} small /></button>
		<button type="button" class="close sc-press sc-press-inset" aria-label={t("window.close")} title={t("window.close")} onclick={() => frame.window?.close()}><Icon name="close" small /></button>
	</div>
{/if}

<style>
	.buttons {
		position: fixed;
		z-index: var(--layer-tooltip);
		top: 0;
		right: 0;
		display: flex;
		align-items: center;
		height: var(--height-bar);
		padding-right: var(--space-4);
	}
	.pressed {
		z-index: var(--layer-beneath);
		opacity: 0;
	}
	.pressed:has(:focus-visible) {
		opacity: 1;
	}
	button {
		--press-ink: var(--color-text-soft);
		display: grid;
		place-items: center;
		width: var(--width-window-button);
		height: var(--height-control);
		border-radius: var(--radius-control);
	}
	.close:hover {
		--press-hover: var(--color-red-fill);
		--press-ink: var(--color-on-red);
	}
</style>
