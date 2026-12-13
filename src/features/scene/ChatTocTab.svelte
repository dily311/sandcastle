<script lang="ts">
	import type { Snippet } from "svelte";
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { Bookmark, ChevronDown, ChevronsDownUp, ChevronsUpDown, Search } from "@lucide/svelte";
	import { IconButton, Input } from "$shared/ui";
	import { preview } from "$/features/character/format";
	import type { MemoryChapter } from "$/features/memory/types";
	import type { SceneBookmark, SceneEvent } from "./types";

	let {
		events,
		chapters = [],
		bookmarks = [],
		readingSeq = null,
		onjump,
		showBookmarks = $bindable(false),
		bookmarksView,
	}: {
		events: SceneEvent[];
		chapters?: MemoryChapter[];
		bookmarks?: SceneBookmark[];
		readingSeq?: number | null;
		onjump: (seq: number) => void;
		showBookmarks?: boolean;
		bookmarksView?: Snippet;
	} = $props();

	let searchOpen = $state(false);
	let searchBox = $state<HTMLDivElement>();
	async function toggleSearch() {
		showBookmarks = false;
		searchOpen = !searchOpen;
		if (!searchOpen) tocQuery = "";
		else {
			await tick();
			searchBox?.querySelector("input")?.focus();
		}
	}

	const chapterBySeq = $derived(new Map(chapters.map((c, i) => [c.seq, { num: i + 1, title: c.title }])));
	const bookmarkBySeq = $derived(new Map(bookmarks.map((b) => [b.seq, b])));

	let tocQuery = $state("");
	const toc = $derived.by(() => {
		const out: {
			kind: "chapter" | "msg";
			seq: number;
			n: number;
			label: string;
			under?: number;
			mark?: SceneBookmark;
		}[] = [];
		let cur: number | undefined;
		for (const ev of events) {
			const ch = chapterBySeq.get(ev.seq);
			if (ch) {
				cur = ev.seq;
				out.push({
					kind: "chapter",
					seq: ev.seq,
					n: ch.num,
					label: $_("chatPanel.chapterLabel", { values: { num: ch.num, title: ch.title } }),
				});
			}
			out.push({
				kind: "msg",
				seq: ev.seq,
				n: ev.seq,
				label: ev.kind === "image" ? $_("scene.illust.summary") : preview(ev.body) || $_("chatPanel.emptyMsg"),
				under: cur,
				mark: bookmarkBySeq.get(ev.seq),
			});
		}
		return out;
	});

	let folded = $state<Set<number>>(new Set());
	function toggleChapter(seq: number) {
		const next = new Set(folded);
		if (next.has(seq)) next.delete(seq);
		else next.add(seq);
		folded = next;
	}

	const hasChapters = $derived(toc.some((t) => t.kind === "chapter"));
	const readingChapter = $derived(
		readingSeq !== null ? toc.find((t) => t.kind === "msg" && t.seq === readingSeq)?.under : undefined,
	);

	let tocList: HTMLOListElement | undefined = $state();
	$effect(() => {
		void readingSeq;
		const el = tocList?.querySelector<HTMLElement>(".current");
		if (el && typeof el.scrollIntoView === "function") el.scrollIntoView({ block: "nearest" });
	});

	const tocShown = $derived.by(() => {
		const q = tocQuery.trim().toLowerCase();
		if (!q) return toc.filter((t) => !(t.kind === "msg" && t.under !== undefined && folded.has(t.under)));
		const num = Number(q.replace("#", ""));
		return toc.filter(
			(t) =>
				t.label.toLowerCase().includes(q) ||
				(t.kind === "msg" && (t.n === num || !!t.mark?.note?.toLowerCase().includes(q))),
		);
	});
</script>

<div class="toc-bar">
	<span class="toc-title">{showBookmarks ? $_("chatView.tabBookmarks") : $_("chatView.tabToc")}</span>
	<span class="tools">
		<IconButton label={$_("chatPanel.tocSearchAria")} size="sm" active={searchOpen && !showBookmarks} onclick={() => void toggleSearch()}><Search /></IconButton>
		{#if folded.size}
			<IconButton label={$_("chatPanel.expandAllAria")} size="sm" disabled={showBookmarks || !hasChapters} onclick={() => (folded = new Set())}><ChevronsUpDown /></IconButton>
		{:else}
			<IconButton
				label={$_("chatPanel.collapseAllAria")}
				size="sm"
				disabled={showBookmarks || !hasChapters}
				onclick={() => (folded = new Set(toc.filter((t) => t.kind === "chapter").map((t) => t.seq)))}
			>
				<ChevronsDownUp />
			</IconButton>
		{/if}
		<IconButton label={$_("chatView.tabBookmarks")} size="sm" active={showBookmarks} onclick={() => (showBookmarks = !showBookmarks)}><Bookmark /></IconButton>
	</span>
</div>
{#if showBookmarks}
	{@render bookmarksView?.()}
{:else}
	{#if searchOpen}
		<div class="toc-search" bind:this={searchBox}>
			<Input bind:value={tocQuery} placeholder={$_("chatPanel.tocSearchPlaceholder")} aria-label={$_("chatPanel.tocSearchAria")}>
				{#snippet leading()}<Search />{/snippet}
			</Input>
		</div>
	{/if}
	<ol class="toc" bind:this={tocList}>
		{#each tocShown as t (t.kind + String(t.seq))}
			{@const cur = t.kind === "msg" ? t.seq === readingSeq : t.seq === readingChapter}
			<li class={t.kind} class:current={cur} aria-current={cur ? "location" : undefined}>
				{#if t.kind === "chapter"}
					<button
						type="button"
						class="fold"
						aria-label={folded.has(t.seq) ? $_("chatPanel.expandChapterAria") : $_("chatPanel.collapseChapterAria")}
						aria-expanded={!folded.has(t.seq)}
						onclick={() => toggleChapter(t.seq)}
					>
						<ChevronDown class={folded.has(t.seq) ? "rot" : ""} />
					</button>
					<button type="button" class="chapter" onclick={() => onjump(t.seq)}>{t.label}</button>
				{:else}
					<button type="button" onclick={() => onjump(t.seq)}><span class="no">#{t.n}</span>{t.label}</button>
				{/if}
				{#if t.mark}
					<ul class="tbm">
						<li>
							<button type="button" onclick={() => onjump(t.seq)} title={$_("chatPanel.jumpToTextTitle")}><Bookmark />{t.mark.note || t.label}</button>
						</li>
					</ul>
				{/if}
			</li>
		{:else}
			<li class="none">{tocQuery ? $_("chatPanel.tocNoMatch") : $_("chatPanel.tocEmpty")}</li>
		{/each}
	</ol>
{/if}

<style>
	.toc-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--border);
		flex: none;
	}
	.toc-title {
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-muted);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.toc-search {
		padding: var(--space-3) var(--space-3) var(--space-2);
	}
	.toc {
		list-style: none;
		margin: 0;
		padding: 0 var(--space-2) var(--space-4);
		overflow: auto;
	}
	.toc li {
		overflow: hidden;
	}
	.tbm {
		list-style: none;
		margin: 0 0 var(--space-1);
		padding: 0 0 0 calc(var(--space-2) + 30px + var(--space-2));
	}
	.toc .tbm button {
		display: block;
		padding: 2px var(--space-2);
		border-left: 2px solid var(--warning);
		border-radius: 0 var(--radius-xs) var(--radius-xs) 0;
		font-size: var(--text-xs);
		white-space: normal;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
	}
	.tbm :global(svg) {
		display: inline;
		width: 11px;
		height: 11px;
		margin-right: 4px;
		vertical-align: -1px;
		color: var(--warning);
	}
	.toc button {
		display: flex;
		gap: var(--space-2);
		width: 100%;
		padding: 6px var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		text-align: left;
		font-size: var(--text-sm);
		color: var(--text-muted);
		cursor: pointer;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.toc button:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.toc button:focus-visible {
		outline-offset: -2px;
	}
	.toc li.current > .chapter {
		color: var(--accent-text);
	}
	.toc li.current > button:not(.fold, .chapter) {
		color: var(--accent-text);
		background: var(--accent-soft);
	}
	.toc .chapter {
		display: flex;
		align-items: center;
	}
	.toc li.chapter {
		position: sticky;
		top: 0;
		z-index: 1;
		background: var(--bg);
	}
	.toc .chapter .fold {
		flex: 0 0 auto;
		width: 24px;
		height: 24px;
		padding: 0;
		display: grid;
		place-items: center;
	}
	.toc .fold :global(svg) {
		width: 14px;
		height: 14px;
		transition: transform var(--duration-fast) var(--ease);
	}
	.toc .fold :global(.rot) {
		transform: rotate(-90deg);
	}
	.toc .chapter button {
		font-weight: 700;
		color: var(--text);
		margin-top: var(--space-2);
	}
	.toc .no {
		width: 30px;
		flex: none;
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
</style>
