<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import { dismiss, toasts } from "./notices.svelte";
</script>

<div class="stack">
	{#each toasts as toast (toast.id)}
		<div class="toast" role={toast.info ? "status" : "alert"}>
			<div><b>{toast.text}</b>{#if toast.detail}<span>{toast.detail}</span>{/if}</div>
			<IconButton icon="close" label={t("common.dismiss")} onclick={() => dismiss(toast.id)} />
		</div>
	{/each}
</div>

<style>
	.stack {
		position: fixed;
		z-index: 30;
		right: calc(var(--space-4) + var(--safe-right));
		bottom: calc(var(--space-4) + var(--safe-bottom));
		left: calc(var(--space-4) + var(--safe-left));
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: var(--space-2);
		pointer-events: none;
	}
	.toast {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		max-width: 26.25rem;
		padding: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--text-primary);
		color: var(--bg-main);
		font-size: var(--fs-secondary);
		pointer-events: auto;
	}
	.toast div {
		display: flex;
		flex-direction: column;
	}
	span {
		font-size: var(--fs-caption);
		opacity: 0.8;
	}
	.toast :global(button) {
		color: inherit;
	}
</style>
