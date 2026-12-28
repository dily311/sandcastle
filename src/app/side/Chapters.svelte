<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { Bookmark } from "../marks.svelte";
	import { chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { removeBanner, removeChapter, renameChapter } from "./chapters";
	import { plain } from "./moments";
	import { createOutline, type Chapter, type Entry } from "./outline.svelte";

	/** The contents of a story: chapters, their entries by number, and the bookmarks under each. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const notes = $derived(chapterNotesOf(story));
	const reader = $derived(app.readerOf(story.id));
	const marks = $derived.by(() => {
		const found = new Map<string, Bookmark[]>();
		for (const b of app.marks.of(story.id)) found.set(b.seq, [...(found.get(b.seq) ?? []), b]);
		return found;
	});
	/** Chapters that differ from how they start out: only the latest one is open. */
	const turned = new SvelteSet<string>();
	const outline = createOutline(app, () => story, () => outline.chapters.map(c => c.seq).filter(isOpen), () => (narrowed ? sought : null));
	const latest = $derived(outline.chapters.at(-1)?.seq);
	const isOpen = (seq: string) => (seq === latest) !== turned.has(seq);
	const anyOpen = $derived(outline.chapters.some(c => isOpen(c.seq)));
	function turn(seq: string) {
		if (!turned.delete(seq)) turned.add(seq);
	}
	function turnAll() {
		const open = !anyOpen;
		for (const { seq } of outline.chapters) if (isOpen(seq) !== open) turn(seq);
	}
	let searching = $state(false);
	let query = $state("");
	let onlyMarked = $state(false);
	const words = $derived(searching ? query.trim().toLocaleLowerCase() : "");
	const narrowed = $derived(onlyMarked || words !== "");
	const sought = $derived({ query: words, only: onlyMarked ? [...marks.keys()] : null, hits: words ? [...marks].filter(([, all]) => all.some(b => b.text.toLocaleLowerCase().includes(words))).map(([seq]) => seq) : [] });
	/** While something is looked for, every chapter that has it is open. */
	const shown = $derived.by(() => {
		const { found } = outline;
		const numbered = (found?.chapters ?? outline.chapters).map((section, i) => ({ section, number: i + 1 }));
		if (!found) return numbered.map(x => ({ ...x, entries: outline.entriesOf(x.section.seq).entries, more: outline.entriesOf(x.section.seq).next !== null }));
		const within = ({ first, entries }: Chapter) => (e: Entry) => e.number >= first && e.number < first + entries;
		return numbered.map(x => ({ ...x, entries: found.entries.filter(within(x.section)), more: false })).filter(x => x.entries.length);
	});
	let renaming = $state.raw<Chapter | null>(null);
	const name = (section: Chapter) => section.title || t("chapters.opening");
	const said = (b: Bookmark) => (b.text ? `"${b.text}"` : t("entry.bookmarked"));
	const menu = (section: Chapter): MenuItem[] => [
		...(section.seq === "0" ? [] : [{ label: t("stories.rename"), icon: "edit" as const, run: () => void (renaming = section) }]),
		...(notes.banners[section.seq] ? [{ label: t("chapters.noBanner"), icon: "image" as const, run: () => void removeBanner(app, story, section.seq) }] : []),
		...(section.seq === "0" ? [] : [{ label: t("chapters.remove"), icon: "trash" as const, danger: true, run: () => void removeChapter(app, story, section.seq) }]),
	];
</script>

<header>
	<h2>{t("side.chapters")}</h2>
	<IconButton icon="search" label={t("chapters.search")} aria-pressed={searching} onclick={() => (searching = !searching)} />
	<IconButton icon="fold" label={t(anyOpen ? "chapters.foldAll" : "chapters.openAll")} disabled={narrowed} onclick={turnAll} />
	<IconButton icon="bookmark" label={t("chapters.onlyMarked")} aria-pressed={onlyMarked} onclick={() => (onlyMarked = !onlyMarked)} />
</header>
{#if searching}<div class="search"><TextField label={t("chapters.search")} bare type="search" placeholder={t("chapters.search")} bind:value={query} /></div>{/if}
<div class="contents">
	{#each shown as { section, number, entries, more } (section.seq)}
		{@const open = outline.found !== null || isOpen(section.seq)}
		<section aria-label={name(section)}>
			<div class="chapter">
				<button type="button" aria-expanded={open} disabled={narrowed} onclick={() => turn(section.seq)}><span class="caret" class:open><Icon name="forward" small /></span><b>{t("chapters.number", { count: String(number) })} · {name(section)}</b></button>
				{#if menu(section).length}<Menu label={t("chapters.menu", { name: name(section) })} items={menu(section)} />{/if}
			</div>
			{#if open}
				{#if notes.banners[section.seq]}<div class="banner"><div data-part="chapter-picture"><Picture sha256={notes.banners[section.seq]} /></div></div>{/if}
				<ol>
					{#each entries as entry (entry.seq)}
						<li>
							<button type="button" class="entry" title={t("moment.open")} onclick={() => app.show(story.id, entry.seq)}><span class="number">#{entry.number}</span><span class="words">{plain(entry.words)}</span>{#if entry.channel !== "scene"}<Icon name="phone" small />{/if}</button>
							{#each marks.get(entry.seq) ?? [] as mark (mark.id)}
								<div class="mark">
									<button type="button" title={t("moment.open")} onclick={() => app.show(story.id, mark.seq, mark.text)}><Icon name="bookmark" small /><span class="words">{said(mark)}</span></button>
									<IconButton icon="close" label={t("side.delete", { name: said(mark) })} onclick={() => reader && app.marks.remove(story.id, reader, mark.id)} />
								</div>
							{/each}
						</li>
					{/each}
					{#if !section.entries}<li class="none">{t("chapters.empty")}</li>{/if}
				</ol>
				{#if more}<div class="more"><Button onclick={() => outline.more(section.seq)}>{t("library.moreImages")}</Button></div>{/if}
			{/if}
		</section>
	{:else}
		{#if outline.loaded}<p class="none">{t(outline.found ? "common.noMatch" : "story.empty")}</p>{/if}
	{/each}
	{#if outline.found?.next}<div class="more"><Button onclick={outline.moreFound}>{t("library.moreImages")}</Button></div>{/if}
</div>

{#if renaming}
	{@const { seq, title } = renaming}
	<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = null), void renameChapter(app, story, seq, name))} onclose={() => (renaming = null)} />
{/if}

<style>
	header {
		position: sticky;
		z-index: var(--layer-content);
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-4);
		padding: var(--space-4) var(--panel-end, var(--space-12)) var(--space-4) var(--space-12);
		border-bottom: var(--stroke-thin) solid var(--color-line);
		background: var(--color-panel);
		color: var(--color-text-soft);
	}
	h2 {
		flex: 1;
		font: var(--text-body-strong);
	}
	header :global([aria-pressed="true"]) {
		background: var(--color-selected);
		color: var(--color-on-selected);
	}
	header :global(button:disabled) {
		opacity: var(--opacity-off);
	}
	.more {
		display: flex;
		justify-content: center;
		padding: var(--space-8);
	}
	.search {
		padding: var(--space-8) var(--panel-end, var(--space-12)) 0 var(--space-12);
	}
	.contents {
		padding: var(--space-8) 0 var(--space-20) var(--space-4);
		font: var(--text-body);
	}
	.chapter,
	.mark {
		display: flex;
		align-items: center;
	}
	button {
		display: flex;
		flex: 1;
		align-items: center;
		min-width: 0;
		border: 0;
		border-radius: var(--radius-control);
		background: transparent;
		color: inherit;
		text-align: left;
	}
	button:hover:enabled {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.chapter > button {
		gap: var(--space-8);
		min-height: var(--height-property);
		padding: 0 var(--space-8);
	}
	.caret {
		display: inline-flex;
		flex: 0 0 1.5rem;
	}
	.caret.open > :global(.icon) {
		transform: rotate(90deg);
	}
	b,
	.words {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.banner {
		padding: var(--space-4) var(--space-8) var(--space-8);
	}
	.banner > div {
		position: relative;
		overflow: hidden;
		border-radius: var(--radius-control);
	}
	.banner :global(img) {
		display: block;
		width: 100%;
		height: 5rem;
		border-radius: var(--radius-control);
		object-fit: cover;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	/* Long stories have thousands of these. */
	li {
		content-visibility: auto;
		contain-intrinsic-height: auto 2rem;
	}
	.entry {
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-control);
		padding: 0 var(--space-8);
	}
	.number {
		flex: 0 0 auto;
		min-width: 1.5rem;
		color: var(--color-text-soft);
		font-variant-numeric: tabular-nums;
	}
	.entry .words {
		flex: 1;
	}
	.entry > :global(.icon) {
		flex-shrink: 0;
		color: var(--color-text-soft);
	}
	.mark {
		margin: var(--space-2) 0 var(--space-4) 2.5rem;
		border-left: var(--stroke-thick) solid var(--color-accent);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.mark > button:first-child {
		gap: var(--space-6);
		min-height: var(--height-pill);
		padding: 0 var(--space-8);
	}
	.mark > button:first-child > :global(.icon) {
		flex-shrink: 0;
		color: var(--color-accent-text);
	}
	.none {
		padding: var(--space-8);
		color: var(--color-text-soft);
	}
</style>
