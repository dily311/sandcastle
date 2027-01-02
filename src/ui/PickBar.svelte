<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";

	/** Stands in for the tools of a list while several things are picked. `body` is asked before they are deleted. */
	let { count, all, body, onall, ondelete, onclose }: { count: number; all: boolean; body: string; onall: () => void; ondelete: () => void; onclose: () => void } = $props();
	let asking = $state(false);
</script>

<div class="bar" role="toolbar" aria-label={t("shape.pickMany")}>
	<span role="status">{t("story.picked", { count: String(count) })}</span>
	<Button onclick={onall}>{t(all ? "shape.none" : "shape.all")}</Button>
	<Button look="danger" disabled={!count} onclick={() => (asking = true)}>{t("stories.deleteConfirm")}</Button>
	<span class="cancel"><Button onclick={onclose}>{t("common.cancel")}</Button></span>
</div>
{#if asking}
	<Dialog title={t("shape.deleteTitle", { count: String(count) })} onclose={() => (asking = false)}>
		<p>{body}</p>
		<div class="confirm"><Button onclick={() => (asking = false)}>{t("common.cancel")}</Button><Button look="danger" onclick={() => ((asking = false), ondelete())}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	.bar {
		display: flex;
		flex: 1;
		padding: 0 var(--bleed-icon);
		align-items: center;
		gap: var(--space-8);
	}
	.bar :global(button) {
		--height-button: var(--height-control);
	}
	[role="status"] {
		margin-right: var(--space-4);
		font: var(--text-body-strong);
		font-variant-numeric: tabular-nums;
	}
	.cancel {
		margin-left: auto;
	}
	p {
		color: var(--color-text-soft);
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
