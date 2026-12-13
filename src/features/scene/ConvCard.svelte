<script lang="ts">
	import { Ellipsis } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import type { Character } from "$/features/character/library.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { Avatar } from "$shared/ui";
	import { relative } from "./time";
	import type { StorySummary } from "./types";

	let { story: s, host, depth, showAvatar, selected, expanded, onopen, oncontextmenu, onmenu }: {
		story: StorySummary;
		host: Pick<Character, "name" | "avatar" | "avatarFit" | "color">;
		depth: number;
		showAvatar: boolean;
		selected: boolean;
		expanded: boolean;
		onopen: () => void;
		oncontextmenu: (e: MouseEvent) => void;
		onmenu?: (e: MouseEvent) => void;
	} = $props();

	const title = $derived(s.title || $_("convCard.untitled"));
</script>

<li class="row" class:on={selected} style:--depth={depth}>
	<button
		type="button"
		class="open"
		aria-label={title}
		aria-current={selected ? "true" : undefined}
		title="{host.name} · {title}{s.at ? ` · ${relative(s.at)}` : ''}"
		onclick={() => onopen()}
		{oncontextmenu}
	>
		{#if showAvatar}
			<Avatar name={host.name} src={fileSrc(host.avatar)} fit={host.avatarFit} color={host.color} size={18} />
		{/if}
		<span class="t">{title}</span>
	</button>
	{#if onmenu}
		<button
			type="button"
			class="more"
			aria-label={$_("settings.chrome.convMenuAria", { values: { title } })}
			title={$_("settings.chrome.menuTitle")}
			aria-haspopup="menu"
			aria-expanded={expanded}
			onclick={onmenu}
		>
			<Ellipsis />
		</button>
	{/if}
</li>

<style>
	.row {
		position: relative;
		display: flex;
		align-items: center;
		border-radius: var(--radius-sm);
	}
	.row:focus-within {
		background: var(--surface-hover);
	}
	@media (hover: hover) {
		.row:hover {
			background: var(--surface-hover);
		}
	}
	.row.on {
		background: var(--surface-active);
	}
	.open {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		height: 30px;
		padding: 0 var(--space-2) 0 calc(var(--space-2) + var(--depth, 0) * 16px);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
	}
	.open:focus-visible {
		outline-offset: -2px;
	}
	.row:hover .open,
	.row.on .open {
		color: var(--text);
	}
	.t {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.more {
		position: absolute;
		top: 3px;
		right: 4px;
		display: grid;
		opacity: 0;
		pointer-events: none;
		place-items: center;
		width: 24px;
		height: 24px;
		padding: 0;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.more :global(svg) {
		width: 15px;
		height: 15px;
	}
	.more:hover {
		background: var(--surface-active);
		color: var(--text);
	}
	.row:hover .more,
	.row:focus-within .more,
	.more[aria-expanded="true"] {
		opacity: 1;
		pointer-events: auto;
	}
	@media (pointer: coarse) {
		.open {
			height: var(--touch-target);
		}
	}
</style>
