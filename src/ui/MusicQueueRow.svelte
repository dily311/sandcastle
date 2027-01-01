<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";
	let { title, credits = "", current = false, disabled = false, art, index, onplay, oncontextmenu }: {
		title: string; credits?: string; current?: boolean; disabled?: boolean;
		art: Snippet; index?: number; onplay: () => unknown; oncontextmenu?: (e: MouseEvent) => void;
	} = $props();
</script>
<li data-widget-row={index} {oncontextmenu}><button type="button" class="sc-press sc-press-inset" aria-current={current ? "true" : undefined} {disabled} onclick={onplay}>{@render art()}<span class="words"><span>{title}</span>{#if credits}<small>{credits}</small>{/if}</span>{#if current}<Icon name="music" small />{/if}</button></li>
<style>
	button {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-item);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		text-align: left;
	}
	button[aria-current] { font: var(--text-body-strong); }
	button[aria-current] > :global(.icon) { color: var(--color-accent-text); }
	.words { display: flex; flex: 1; flex-direction: column; min-width: 0; }
	.words > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	small { color: var(--color-text-soft); font: var(--text-caption); }
</style>
