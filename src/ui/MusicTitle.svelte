<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	let { title, credits, oncontextmenu }: { title?: string; credits?: string; oncontextmenu?: (e: MouseEvent) => void } = $props();
</script>

<div class="title" role="presentation" {oncontextmenu}>
	<b title={title}>{title || t("music.nothing")}</b>
	{#if credits}<span>{credits}</span>{/if}
</div>
<style>
	.title {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	b {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		font: var(--text-song);
		overflow-wrap: anywhere;
	}
	span {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
