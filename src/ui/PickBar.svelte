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
	<Button onclick={onclose}>{t("common.cancel")}</Button>
	<Button look="danger" disabled={!count} onclick={() => (asking = true)}>{t("stories.deleteConfirm")}</Button>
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
		align-items: center;
		gap: var(--space-8);
	}
	.bar > :global(button) {
		min-height: var(--height-control);
	}
	span {
		flex: 1;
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
