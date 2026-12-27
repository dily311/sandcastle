<script lang="ts">
	import { t } from "$/i18n/index.svelte";

	/** Commands that fit what is typed. The field keeps the focus and passes its keys on. */
	let { options, at, onpick }: { options: { name: string; about: string }[]; at: number; onpick: (name: string) => void } = $props();
	const see = (on: boolean) => (row: HTMLElement) => void (on && row.scrollIntoView?.({ block: "nearest" }));
</script>

<ul role="listbox" aria-label={t("slash.list")}>
	{#each options as option, i (option.name)}
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<li role="option" tabindex="-1" aria-selected={i === at} {@attach see(i === at)} onpointerdown={e => e.preventDefault()} onclick={() => onpick(option.name)}><b>/{option.name}</b><span>{option.about}</span></li>
	{/each}
</ul>

<style>
	ul {
		max-height: 15rem;
		margin: 0 0 var(--space-8);
		padding: var(--space-4);
		overflow-y: auto;
		border-radius: var(--radius-control);
		background: var(--color-popover);
		box-shadow: var(--shadow-popover);
		list-style: none;
	}
	li {
		display: flex;
		align-items: baseline;
		gap: var(--space-12);
		padding: var(--space-6) var(--space-12);
		border-radius: var(--radius-small);
		font: var(--text-body);
		cursor: pointer;
	}
	li:hover,
	[aria-selected="true"] {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	b {
		flex: 0 0 6.5rem;
		font-weight: var(--weight-medium);
	}
	span {
		min-width: 0;
		color: var(--color-text-soft);
	}
</style>
