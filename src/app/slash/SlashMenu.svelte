<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { suggest } from "./commands";

	/** Commands that fit what is typed. The field keeps the focus and passes its keys on. */
	let { options, at, onpick }: { options: ReturnType<typeof suggest>; at: number; onpick: (name: string) => void } = $props();
	const see = (on: boolean) => (row: HTMLElement) => void (on && row.scrollIntoView?.({ block: "nearest" }));
</script>

<ul role="listbox" aria-label={t("slash.list")}>
	{#each options as { name, icon, about }, i (name)}
		<!-- svelte-ignore a11y_click_events_have_key_events -->
		<li role="option" tabindex="-1" aria-selected={i === at} {@attach see(i === at)} onpointerdown={e => e.preventDefault()} onclick={() => onpick(name)}><Icon name={icon} /><b>{name}</b><span>{about}</span></li>
	{/each}
</ul>

<style>
	ul {
		max-height: min(22rem, 50vh);
		margin: 0;
		padding: var(--space-6);
		overflow-y: auto;
		border-radius: var(--radius-card);
		background: var(--color-popover);
		box-shadow: var(--shadow-popover);
		list-style: none;
		scrollbar-width: thin;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		min-height: var(--height-row);
		padding: var(--space-6) var(--space-10);
		border-radius: var(--radius-control);
		font: var(--text-body);
		cursor: pointer;
	}
	li:hover,
	[aria-selected="true"] {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	b {
		flex: none;
		font: var(--text-body-strong);
	}
	span {
		overflow: hidden;
		color: var(--color-text-faint);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
