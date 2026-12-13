<script lang="ts">
	import { _ } from "svelte-i18n";
	import { Pencil, Pin, PinOff, Trash2 } from "@lucide/svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { absolute, relative } from "./time";
	import type { StorySummary } from "./types";

	interface Props {
		story: StorySummary;
		selected?: boolean;
		compact?: boolean;
		onopen: () => void;
		onrename?: (title: string) => void;
		onpin?: (pinned: boolean) => void;
		ondelete?: () => void;
	}

	let { story, selected = false, compact = false, onopen, onrename, onpin, ondelete }: Props = $props();

	const title = $derived(story.title || $_("convCard.untitled"));
	const castNames = $derived((story.castActors ?? []).map((a) => a.name).filter(Boolean).join(" · "));

	let editing = $state(false);
	let draft = $state("");

	function startEdit() {
		if (!onrename) return;
		draft = story.title;
		editing = true;
	}

	function commit() {
		if (!editing) return;
		editing = false;
		const trimmed = draft.trim();
		if (trimmed && trimmed !== story.title) {
			onrename?.(trimmed);
		}
	}

	function focusSelect(el: HTMLInputElement) {
		el.focus();
		el.select();
	}

	async function handleDelete() {
		if (!ondelete) return;
		const ok = await confirmAction({
			title: $_("convCard.deleteTitle"),
			message: $_("convCard.deleteMsg", { values: { title } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		ondelete();
	}

	let menu = $state<{ x: number; y: number } | null>(null);
	const items = $derived.by((): MenuItem[] => {
		const out: MenuItem[] = [];
		if (onrename) {
			out.push({ label: $_("convCard.rename"), icon: Pencil, onselect: startEdit });
		}
		if (onpin) {
			out.push({
				label: story.pinned ? $_("convCard.unpin") : $_("convCard.pinTop"),
				icon: story.pinned ? PinOff : Pin,
				onselect: () => onpin(!story.pinned),
			});
		}
		if (ondelete) {
			out.push({
				label: $_("common.delete"),
				icon: Trash2,
				danger: true,
				separator: out.length > 0,
				onselect: () => void handleDelete(),
			});
		}
		return out;
	});
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="card"
	class:selected
	class:compact
	oncontextmenu={(e) => {
		if (!items.length) return;
		e.preventDefault();
		menu = { x: e.clientX, y: e.clientY };
	}}
>
	<div class="top">
		{#if editing}
			<input
				class="rename"
				bind:value={draft}
				use:focusSelect
				aria-label={$_("convCard.nameAria")}
				onkeydown={(e) => {
					if (e.key === "Enter") commit();
					if (e.key === "Escape") editing = false;
				}}
				onblur={commit}
			/>
		{:else}
			<button
				type="button"
				class="title"
				aria-current={selected ? "true" : undefined}
				onclick={onopen}
				{title}
			>
				{title}
			</button>
		{/if}
		{#if onrename || onpin}
			<div class="quick">
				{#if onrename}
					<IconButton label={$_("convCard.rename")} size="sm" onclick={startEdit}><Pencil /></IconButton>
				{/if}
				{#if onpin}
					<IconButton
						label={story.pinned ? $_("convCard.unpin") : $_("convCard.pinTop")}
						size="sm"
						active={Boolean(story.pinned)}
						onclick={() => onpin(!story.pinned)}
					>
						<Pin class={story.pinned ? "pinned" : ""} />
					</IconButton>
				{/if}
			</div>
		{/if}
	</div>
	<div class="bottom">
		<span class="meta">
			{#if story.at}
				<time title={absolute(story.at)}>{relative(story.at)}</time>
			{/if}
			{#if castNames}
				<span class="cast">{castNames}</span>
			{/if}
		</span>
		{#if ondelete}
			<div class="tools">
				<IconButton label={$_("common.delete")} size="sm" onclick={() => void handleDelete()}><Trash2 /></IconButton>
			</div>
		{/if}
	</div>
</div>
<ContextMenu at={menu} {items} label={$_("convCard.menuAria")} onclose={() => (menu = null)} />

<style>
	.card {
		display: flex;
		flex-direction: column;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		transition:
			border-color var(--duration-fast) var(--ease),
			box-shadow var(--duration-fast) var(--ease);
	}
	.card:hover {
		border-color: var(--border-strong);
		box-shadow: var(--shadow-sm);
	}
	.card.selected {
		border-color: var(--accent);
		box-shadow: 0 0 0 1px var(--accent);
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-2) var(--space-2) var(--space-4);
	}
	.title {
		flex: 1;
		min-width: 0;
		padding: 0;
		border: none;
		background: none;
		text-align: left;
		font-weight: 700;
		font-size: var(--text-lg);
		color: var(--accent-text);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.title:hover {
		text-decoration: underline;
	}
	.rename {
		flex: 1;
		min-width: 0;
		height: 28px;
		padding: 0 var(--space-2);
		border: 1px solid var(--accent);
		border-radius: var(--radius-xs);
		background: var(--surface);
		font-weight: 700;
		outline: none;
	}
	.quick,
	.tools {
		display: flex;
		flex: none;
	}
	.quick :global(.pinned) {
		fill: var(--accent);
		color: var(--accent);
		transform: rotate(45deg);
	}
	.bottom {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: 0 var(--space-2) var(--space-2) var(--space-4);
	}
	.meta {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-width: 0;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.meta time {
		flex: none;
		cursor: help;
	}
	.cast {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.compact .top {
		padding: var(--space-2) var(--space-1) 0 var(--space-3);
	}
	.compact .title {
		font-size: var(--text-sm);
	}
	.compact .bottom {
		padding: 0 var(--space-1) var(--space-1) var(--space-3);
	}
	.compact .meta {
		font-size: var(--text-xs);
	}
	.compact .quick :global(.icon-btn:not(.active)),
	.compact .tools {
		opacity: 0;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.compact:hover .quick :global(.icon-btn),
	.compact:hover .tools,
	.compact:focus-within .quick :global(.icon-btn),
	.compact:focus-within .tools {
		opacity: 1;
	}
</style>
