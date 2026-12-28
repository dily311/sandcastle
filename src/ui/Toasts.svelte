<script lang="ts">
	import type { NoticePlaceV1 } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import { dismiss, toasts } from "./notices.svelte";

	let { place = "bottom" }: { place?: NoticePlaceV1 } = $props();
</script>

<div class="stack" data-place={place}>
	{#each toasts as toast (toast.id)}
		<div class="toast" data-part="inverse" role={toast.info ? "status" : "alert"}>
			<div><b>{toast.text}</b>{#if toast.detail}<span>{toast.detail}</span>{/if}</div>
			<IconButton icon="close" label={t("common.dismiss")} onclick={() => dismiss(toast.id)} />
		</div>
	{/each}
</div>

<style>
	.stack {
		position: fixed;
		z-index: var(--layer-tooltip);
		right: calc(var(--space-16) + var(--safe-right));
		bottom: calc(var(--space-16) + var(--safe-bottom));
		left: calc(var(--space-16) + var(--safe-left));
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-8);
		pointer-events: none;
	}
	/* Under the first line, where the buttons of the window are. The newest one is nearest to the edge. */
	[data-place^="top"] {
		top: calc(var(--height-bar) + var(--space-8) + var(--safe-top));
		bottom: auto;
		flex-direction: column-reverse;
	}
	[data-place$="left"] {
		align-items: flex-start;
	}
	[data-place$="right"] {
		align-items: flex-end;
	}
	.toast {
		--color-text-soft: var(--color-on-inverse);
		--color-hover: color-mix(in srgb, var(--color-on-inverse) var(--mix-press), transparent);
		--color-pressed: color-mix(in srgb, var(--color-on-inverse) var(--mix-pressed), transparent);
		display: flex;
		align-items: center;
		gap: var(--space-8);
		max-width: var(--width-dialog);
		padding: var(--space-6) var(--space-8) var(--space-6) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-inverse);
		box-shadow: var(--shadow-popover);
		color: var(--color-on-inverse);
		pointer-events: auto;
		animation: sc-rise var(--motion-enter) var(--ease-out);
	}
	.toast div {
		display: flex;
		flex-direction: column;
	}
	b {
		font: var(--text-body-medium);
	}
	span {
		font: var(--text-caption);
	}
</style>
