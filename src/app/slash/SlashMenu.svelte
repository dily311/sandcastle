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
		margin: 0 0 var(--space-2);
		padding: var(--space-1);
		overflow-y: auto;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
		box-shadow: var(--shadow-popover);
		list-style: none;
	}
	li {
		display: flex;
		align-items: baseline;
		gap: var(--space-3);
		padding: 0.375rem var(--space-3);
		border-radius: 0.375rem;
		font-size: var(--fs-secondary);
		cursor: pointer;
	}
	li:hover,
	[aria-selected="true"] {
		background: var(--bg-hover);
	}
	b {
		flex: 0 0 6.5rem;
		font-weight: var(--fw-medium);
	}
	span {
		min-width: 0;
		color: var(--text-secondary);
	}
</style>
