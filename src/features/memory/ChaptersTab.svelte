<script lang="ts">
	import { tick, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { Pencil, Search } from "@lucide/svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button, ContextMenu, IconButton, Input, Spinner, type MenuItem } from "$shared/ui";
	import type { MemoryStore } from "./memoryStore.svelte";
	import type { MemoryChapter } from "./types";

	interface Props {
		storyId: string;
		store: MemoryStore;
		onjump: (seq: number) => void;
	}

	let { storyId, store, onjump }: Props = $props();

	let searchOpen = $state(false);
	let query = $state("");
	let searchBox = $state<HTMLDivElement | undefined>();

	let editingSeq = $state<number | null>(null);
	let titleDraft = $state("");
	let saving = $state(false);

	let menuAt = $state<{ x: number; y: number } | null>(null);
	let menuItems = $state<MenuItem[]>([]);

	const loadStoryId = $derived(storyId);

	$effect(() => {
		const sid = loadStoryId;
		editingSeq = null;
		titleDraft = "";
		if (!sid) return;
		untrack(() => {
			void store.loadChapters(sid);
		});
	});

	const filtered = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return store.chapters.map((ch, idx) => ({ ch, num: idx + 1 }));
		const numQuery = Number(q.replace("#", ""));
		return store.chapters
			.map((ch, idx) => ({ ch, num: idx + 1 }))
			.filter(({ ch, num }) => ch.title.toLowerCase().includes(q) || ch.seq === numQuery || num === numQuery);
	});

	async function toggleSearch() {
		searchOpen = !searchOpen;
		if (!searchOpen) {
			query = "";
		} else {
			await tick();
			searchBox?.querySelector("input")?.focus();
		}
	}

	function startRename(ch: MemoryChapter) {
		editingSeq = ch.seq;
		titleDraft = ch.title;
	}

	function cancelRename() {
		editingSeq = null;
		titleDraft = "";
	}

	async function saveRename(seq: number) {
		if (saving) return;
		const trimmed = titleDraft.trim();
		if (!trimmed) return;
		saving = true;
		try {
			await store.renameChapter(storyId, seq, trimmed);
			editingSeq = null;
			titleDraft = "";
			toasts.show({ tone: "success", message: $_("memory.toc.renamedToast") });
		} catch {
			// toast handled by IPC client
		} finally {
			saving = false;
		}
	}

	function openContext(e: MouseEvent, ch: MemoryChapter) {
		e.preventDefault();
		menuItems = [
			{
				id: "rename",
				label: $_("memory.toc.renameAria"),
				icon: Pencil,
				onselect: () => startRename(ch),
			},
		];
		menuAt = { x: e.clientX, y: e.clientY };
	}
</script>

<div class="toc-wrap">
	<div class="toc-bar">
		<span class="toc-title">
			{$_("memory.toc.heading")}
			{#if store.chapters.length > 0}
				<span class="toc-count">{$_("memory.toc.count", { values: { count: store.chapters.length } })}</span>
			{/if}
		</span>
		<span class="tools">
			<IconButton
				label={$_("memory.toc.searchAria")}
				size="sm"
				active={searchOpen}
				onclick={() => void toggleSearch()}
			>
				<Search />
			</IconButton>
		</span>
	</div>

	{#if searchOpen}
		<div class="toc-search" bind:this={searchBox}>
			<Input
				bind:value={query}
				placeholder={$_("memory.toc.searchPlaceholder")}
				aria-label={$_("memory.toc.searchAria")}
			>
				{#snippet leading()}<Search />{/snippet}
			</Input>
		</div>
	{/if}

	{#if store.chaptersLoading}
		<div class="loading"><Spinner /></div>
	{:else}
		<ol class="toc">
			{#each filtered as item (`${item.ch.story}:${item.ch.seq}`)}
				<li class="chapter-row" class:editing={editingSeq === item.ch.seq}>
					{#if editingSeq === item.ch.seq}
						<form
							class="rename-form"
							onsubmit={(e) => {
								e.preventDefault();
								void saveRename(item.ch.seq);
							}}
						>
							<Input
								bind:value={titleDraft}
								placeholder={$_("memory.toc.renamePlaceholder")}
								aria-label={$_("memory.toc.renameInputAria")}
								onkeydown={(e) => {
									if (e.key === "Escape") {
										e.preventDefault();
										cancelRename();
									}
								}}
							/>
							<div class="rename-acts">
								<Button size="sm" variant="ghost" type="button" onclick={cancelRename}>
									{$_("common.cancel")}
								</Button>
								<Button
									size="sm"
									variant="primary"
									type="submit"
									loading={saving}
									disabled={!titleDraft.trim()}
								>
									{$_("common.save")}
								</Button>
							</div>
						</form>
					{:else}
						<button
							type="button"
							class="chapter-btn"
							title={$_("memory.toc.jumpTitle", { values: { seq: item.ch.seq } })}
							onclick={() => onjump(item.ch.seq)}
							oncontextmenu={(e) => openContext(e, item.ch)}
						>
							<span class="no">#{item.ch.seq}</span>
							<span class="label">
								{$_("memory.toc.chapterLabel", { values: { num: item.num, title: item.ch.title } })}
							</span>
						</button>
						<IconButton
							size="sm"
							label={$_("memory.toc.renameAria")}
							onclick={() => startRename(item.ch)}
						>
							<Pencil />
						</IconButton>
					{/if}
				</li>
			{:else}
				<li class="none">{query ? $_("memory.toc.noMatch") : $_("memory.toc.empty")}</li>
			{/each}
		</ol>
	{/if}
</div>

<ContextMenu
	at={menuAt}
	items={menuItems}
	label={$_("memory.toc.menuAria")}
	onclose={() => (menuAt = null)}
/>

<style>
	.toc-wrap {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.toc-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--border);
		flex: none;
	}
	.toc-title {
		display: inline-flex;
		align-items: baseline;
		gap: var(--space-2);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	.toc-count {
		font-weight: 400;
		color: var(--text-faint);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.toc-search {
		padding: var(--space-3) var(--space-3) var(--space-2);
	}
	.loading {
		display: flex;
		justify-content: center;
		padding: var(--space-6) 0;
	}
	.toc {
		list-style: none;
		margin: 0;
		padding: var(--space-2) var(--space-2) var(--space-4);
		overflow: auto;
		flex: 1;
		min-height: 0;
	}
	.chapter-row {
		display: flex;
		align-items: center;
		gap: 2px;
		border-radius: var(--radius-xs);
	}
	.chapter-row:not(.editing):hover {
		background: var(--surface-hover);
	}
	.chapter-btn {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		padding: 6px var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		text-align: left;
		font: inherit;
		font-size: var(--text-sm);
		font-weight: 600;
		color: var(--text);
		cursor: pointer;
	}
	.chapter-btn:focus-visible {
		outline-offset: -2px;
	}
	.no {
		width: 30px;
		flex: none;
		font-weight: 500;
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.rename-form {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2);
	}
	.rename-acts {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
</style>
