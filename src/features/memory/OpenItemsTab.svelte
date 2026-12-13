<script lang="ts">
	import { untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { Check, CornerDownRight } from "@lucide/svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button, Spinner } from "$shared/ui";
	import type { MemoryStore } from "./memoryStore.svelte";

	interface Props {
		storyId: string;
		personaId: string | null;
		store: MemoryStore;
		onjump: (seq: number) => void;
	}

	let { storyId, personaId, store, onjump }: Props = $props();

	const loadKey = $derived(storyId && personaId ? `${storyId}\0${personaId}` : "");

	$effect(() => {
		const key = loadKey;
		if (!key) return;
		const [sid, pid] = key.split("\0");
		untrack(() => {
			void store.loadOpenItems(sid, pid);
		});
	});

	async function handleClose(id: string) {
		if (!personaId) return;
		try {
			await store.closeOpenItem(storyId, personaId, id);
			toasts.show({ tone: "info", message: $_("memory.open.closedToast") });
		} catch (err) {
			toasts.error(err instanceof Error ? err.message : $_("common.unknownError"));
		}
	}

	function formatDay(raw: string): string {
		return raw.length >= 10 ? raw.slice(0, 10) : raw;
	}
</script>

<div class="panel-body">
	<section>
		<h4>
			<span>{$_("memory.open.heading")}</span>
			{#if store.openItems.length > 0}
				<span class="faint">{$_("memory.open.count", { values: { count: store.openItems.length } })}</span>
			{/if}
		</h4>

		{#if store.openItemsLoading}
			<div class="loading"><Spinner /></div>
		{:else if store.openItems.length === 0}
			<p class="panel-none">{$_("memory.open.empty")}</p>
		{:else}
			<ul class="open-list">
				{#each store.openItems as item (item.id)}
					{@const closing = store.isClosingItem(item.id)}
					<li class="open-card">
						<p class="text">{item.text}</p>
						<div class="card-foot">
							<div class="meta">
								{#if item.seq > 0}
									<button
										type="button"
										class="jump-btn"
										title={$_("memory.open.jumpTitle", { values: { seq: item.seq } })}
										onclick={() => onjump(item.seq)}
									>
										<CornerDownRight />
										<span>#{item.seq}</span>
									</button>
								{/if}
								{#if item.at}
									<span class="at">{formatDay(item.at)}</span>
								{/if}
							</div>
							<Button
								size="sm"
								variant="ghost"
								loading={closing}
								disabled={closing || !personaId}
								aria-label={$_("memory.open.closeAria", { values: { text: item.text } })}
								onclick={() => void handleClose(item.id)}
							>
								{#snippet icon()}<Check />{/snippet}
								{$_("memory.open.closeBtn")}
							</Button>
						</div>
					</li>
				{/each}
			</ul>
		{/if}
	</section>
</div>

<style>
	.faint {
		font-weight: 400;
		color: var(--text-faint);
	}
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-6) 0;
	}
	.open-list {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.open-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		min-width: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		border-left: 3px solid var(--accent);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
	}
	.text {
		margin: 0;
		font-size: var(--text-sm);
		line-height: var(--leading);
		color: var(--text);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.card-foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding-top: var(--space-1);
		border-top: 1px solid var(--border);
	}
	.meta {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.jump-btn {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		padding: 2px 6px;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.jump-btn :global(svg) {
		width: 12px;
		height: 12px;
	}
	.jump-btn:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.at {
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
</style>
