<script lang="ts">
	import { displayDate } from "$/ui/time";
	import { language } from "$/i18n/index.svelte";

	/** The time in the story, where some of it has passed. */
	let { atMs, place = null }: { atMs: string; place?: string | null } = $props();
	const at = $derived(new Date(Number(atMs)));
</script>

<div data-part="moment"><span><time datetime={at.toISOString()}>{displayDate(at, language(), { dateStyle: "long", timeStyle: "short" })}</time>{#if place}, {place}{/if}</span></div>

<style>
	div {
		--ink: var(--color-line);
		display: flex;
		align-items: center;
		gap: var(--space-12);
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	div::before,
	div::after {
		flex: 1;
		height: var(--stroke-thin);
		background-color: var(--ink);
		content: "";
	}
</style>
