<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { useApp } from "./state.svelte";

	const { frame } = useApp();
</script>

{#if frame.window && !frame.framed}
	<div class="buttons" role="group" aria-label={t("window.buttons")}>
		<button type="button" aria-label={t("window.minimize")} title={t("window.minimize")} onclick={() => frame.window?.minimize()}><Icon name="minimize" small /></button>
		<button type="button" aria-label={t(frame.maximized ? "window.restore" : "window.maximize")} title={t(frame.maximized ? "window.restore" : "window.maximize")} onclick={() => frame.window?.toggleMaximize()}><Icon name={frame.maximized ? "restore" : "maximize"} small /></button>
		<button type="button" class="close" aria-label={t("window.close")} title={t("window.close")} onclick={() => frame.window?.close()}><Icon name="close" small /></button>
	</div>
{/if}

<style>
	.buttons {
		position: fixed;
		/* Over the drawers, which are 10. */
		z-index: 20;
		top: 0;
		right: 0;
		display: flex;
		width: var(--window-buttons);
		height: var(--window-bar);
	}
	button {
		display: grid;
		flex: 1;
		place-items: center;
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--text-secondary);
	}
	button:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	.close:hover {
		background: var(--red);
		color: var(--bg-main);
	}
	button:focus-visible {
		outline-offset: -2px;
	}
</style>
