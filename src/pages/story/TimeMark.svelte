<script lang="ts">
	import { language } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** The time in the story, where some of it has passed. */
	let { atMs, place = null }: { atMs: string; place?: string | null } = $props();
	const at = $derived(new Date(Number(atMs)));
</script>

<p><Icon name="clock" small /><time datetime={at.toISOString()}>{at.toLocaleString(language(), { dateStyle: "long", timeStyle: "short" })}</time>{#if place} · {place}{/if}</p>

<style>
	p {
		display: flex;
		align-self: center;
		align-items: center;
		gap: 0.375rem;
		padding: 0.25rem 0.625rem;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
	}
</style>
