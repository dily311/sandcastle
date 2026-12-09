<script lang="ts">
	// 대화 오른쪽 패널 > 목차 탭 (감사 A-01: ChatPanel.svelte에서 책임 분리)
	import { _ } from "svelte-i18n";
	import { Bookmark, ChevronDown, ChevronsDownUp, ChevronsUpDown, Pencil, Search, X } from "@lucide/svelte";
	import { ContextMenu, IconButton, Input, type MenuItem } from "$shared/ui";
	import { promptText } from "$shared/stores/confirm.svelte";
	import { bookmarksOf, onCurrentSwipe, type ChatBookmark } from "./bookmarks";
	import { preview } from "./format";
	import type { Conversation } from "./library.svelte";
	import { metaOf, type ChatSession } from "./session.svelte";

	let {
		conv,
		session,
		chapters,
		reading = null,
		onjump,
	}: {
		conv: Conversation;
		session: ChatSession;
		chapters: Record<string, number>;
		reading?: string | null;
		onjump: (messageId: string, mark?: ChatBookmark) => void;
	} = $props();

	const marks = $derived(bookmarksOf(conv));
	const msgNo = $derived(new Map(session.messages.map((m, i) => [m.id, i + 1])));
	const msgById = $derived(new Map(session.messages.map((m) => [m.id, m])));
	const onShownSwipe = (b: ChatBookmark) => {
		const m = msgById.get(b.messageId);
		return !m || onCurrentSwipe(b, metaOf(m).swipeId ?? 0);
	};
	const marksOfMsg = $derived.by(() => {
		const map = new Map<string, ChatBookmark[]>();
		for (const b of marks) map.set(b.messageId, [...(map.get(b.messageId) ?? []), b]);
		return map;
	});

	let tocQuery = $state("");
	const toc = $derived.by(() => {
		const out: { kind: "chapter" | "msg"; id: string; n: number; label: string; under?: string; marks?: ChatBookmark[] }[] = [];
		let cur: string | undefined;
		session.messages.forEach((m, i) => {
			const meta = metaOf(m);
			if (meta.chapter) {
				cur = m.id;
				out.push({ kind: "chapter", id: m.id, n: chapters[m.id], label: $_("chatPanel.chapterLabel", { values: { num: chapters[m.id], title: meta.chapter } }) });
			}
			out.push({
				kind: "msg",
				id: m.id,
				n: i + 1,
				label: meta.hidden ? $_("chatPanel.hiddenMsg") : preview(m.content) || $_("chatPanel.emptyMsg"),
				under: cur,
				marks: marksOfMsg.get(m.id),
			});
		});
		return out;
	});

	let folded = $state<Set<string>>(new Set());
	function toggleChapter(id: string) {
		const next = new Set(folded);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		folded = next;
	}

	const hasChapters = $derived(toc.some((t) => t.kind === "chapter"));
	const readingChapter = $derived(reading ? toc.find((t) => t.kind === "msg" && t.id === reading)?.under : undefined);

	let tocList: HTMLOListElement | undefined = $state();
	$effect(() => {
		void reading;
		const el = tocList?.querySelector<HTMLElement>(".current");
		el?.scrollIntoView({ block: "nearest" });
	});

	const tocShown = $derived.by(() => {
		const q = tocQuery.trim().toLowerCase();
		if (!q) return toc.filter((t) => !(t.kind === "msg" && t.under && folded.has(t.under)));
		const num = Number(q.replace("#", ""));
		return toc.filter(
			(t) => t.label.toLowerCase().includes(q) || (t.kind === "msg" && (t.n === num || !!t.marks?.some((b) => b.text.toLowerCase().includes(q)))),
		);
	});

	let tocMenuAt = $state<{ x: number; y: number } | null>(null);
	let tocMenuItems: MenuItem[] = $state([]);

	function tocContext(e: MouseEvent, id: string) {
		e.preventDefault();
		const m = session.messages.find((x) => x.id === id);
		if (!m) return;
		const cur = metaOf(m).chapter;
		const rename = async () => {
			const t = await promptText({
				title: cur ? $_("chatPanel.chapterRenameTitle") : $_("chatPanel.chapterAddTitle"),
				message: cur ? $_("chatPanel.chapterRenameMsg") : $_("chatPanel.chapterAddMsg", { values: { num: msgNo.get(id) ?? 0 } }),
				input: { value: cur ?? "", placeholder: $_("chatPanel.chapterPlaceholder") },
				confirmLabel: cur ? $_("chatPanel.renameConfirm") : $_("chatPanel.createBtn"),
			});
			if (t !== null && t !== undefined) await session.setChapter(m, t.trim() || null);
		};
		tocMenuItems = cur
			? [
					{ label: $_("chatPanel.chapterRenameTitle"), icon: Pencil, onselect: rename },
					{ label: $_("chatPanel.removeChapterMenu"), icon: X, danger: true, separator: true, onselect: () => session.setChapter(m, null) },
				]
			: [
					{
						label: $_("chatPanel.startChapterHere"),
						icon: Bookmark,
						onselect: () => session.setChapter(m, preview(m.content).slice(0, 20).trim() || `#${msgNo.get(id)}`),
					},
					{ label: $_("chatPanel.startChapterNamed"), icon: Pencil, onselect: rename },
				];
		tocMenuAt = { x: e.clientX, y: e.clientY };
	}
</script>

<div class="toc-search">
	<Input bind:value={tocQuery} placeholder={$_("chatPanel.tocSearchPlaceholder")} aria-label={$_("chatPanel.tocSearchAria")}>
		{#snippet leading()}<Search />{/snippet}
	</Input>
	{#if hasChapters}
		{#if folded.size}
			<IconButton label={$_("chatPanel.expandAllAria")} size="sm" onclick={() => (folded = new Set())}><ChevronsUpDown /></IconButton>
		{:else}
			<IconButton label={$_("chatPanel.collapseAllAria")} size="sm" onclick={() => (folded = new Set(toc.filter((t) => t.kind === "chapter").map((t) => t.id)))}>
				<ChevronsDownUp />
			</IconButton>
		{/if}
	{/if}
</div>
<ol class="toc" bind:this={tocList}>
	{#each tocShown as t (t.kind + t.id)}
		{@const cur = t.kind === "msg" ? t.id === reading : t.id === readingChapter}
		<li class={t.kind} class:current={cur} aria-current={cur ? "location" : undefined}>
			{#if t.kind === "chapter"}
				<button
					class="fold"
					aria-label={folded.has(t.id) ? $_("chatPanel.expandChapterAria") : $_("chatPanel.collapseChapterAria")}
					aria-expanded={!folded.has(t.id)}
					onclick={() => toggleChapter(t.id)}
				>
					<ChevronDown class={folded.has(t.id) ? "rot" : ""} />
				</button>
				<button class="chapter" onclick={() => onjump(t.id)} oncontextmenu={(e) => tocContext(e, t.id)}>{t.label}</button>
			{:else}
				<button onclick={() => onjump(t.id)} oncontextmenu={(e) => tocContext(e, t.id)}><span class="no">#{t.n}</span>{t.label}</button>
			{/if}
			{#if t.marks?.length}
				<ul class="tbm">
					{#each t.marks as b (b.id)}
						<li class:dim={!onShownSwipe(b)}>
							<button onclick={() => onjump(t.id, b)} title={$_("chatPanel.jumpToTextTitle")}><Bookmark />{b.text}</button>
						</li>
					{/each}
				</ul>
			{/if}
		</li>
	{:else}
		<li class="none">{tocQuery ? $_("chatPanel.tocNoMatch") : $_("chatPanel.tocEmpty")}</li>
	{/each}
</ol>
<ContextMenu at={tocMenuAt} items={tocMenuItems} label={$_("chatPanel.tocMenuAria")} onclose={() => (tocMenuAt = null)} />

<style>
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
	.dim {
		opacity: 0.45;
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
	.toc li.current > .chapter,
	.toc li.current > :global(.chapter) {
		color: var(--accent-text);
	}
	.toc li.current > button:not(.fold, .chapter),
	.toc li.current > :global(button:not(.fold, .chapter)) {
		color: var(--accent-text);
		background: var(--accent-soft);
	}
	.toc .chapter {
		display: flex;
		align-items: center;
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
