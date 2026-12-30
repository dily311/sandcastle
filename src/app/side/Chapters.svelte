<script lang="ts">
	import { tick, untrack } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryLengthV1 as Length, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { readingAt } from "$/pages/story/places";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Picture from "$/ui/Picture.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import type { Bookmark } from "../marks.svelte";
	import { chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { type Fork, forksOf } from "./branches";
	import { chapterMenu, chapterName, labelEntry, renameChapter, startChapter } from "./chapters";
	import { plain } from "./moments";
	import { createOutline, type Chapter, type Entry } from "./outline.svelte";

	/** The contents of a story: chapters, their entries by number, and under each the bookmarks and the other ways the story went. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const notes = $derived(chapterNotesOf(story));
	const reader = $derived(app.readerOf(story.id));
	const viewerId = $derived(story.personaId ?? null);
	$effect(() => {
		void app.personaEpoch;
		void app.marks.load(story.id, viewerId);
	});
	const marks = $derived.by(() => {
		const found = new Map<string, Bookmark[]>();
		for (const b of app.marks.of(story.id, viewerId)) found.set(b.seq, [...(found.get(b.seq) ?? []), b]);
		return found;
	});
	const family = $derived.by(() => {
		const under = (one: Story): Story[] => [one, ...app.branchesOf(one.id).flatMap(under)];
		return under(app.mainStory(story.id) ?? story);
	});
	let lengths = $state.raw(new Map<string, Length>());
	const stamp = $derived(`${app.changes}:${family.map(s => `${s.id}@${s.updatedAtMs}`).join()}`);
	let measured = 0;
	$effect(() => {
		void stamp;
		untrack(() => void measure());
	});
	async function measure() {
		const mine = ++measured;
		try {
			const found = family.length > 1 ? await app.commands.storyLengthsV1(family.map(s => s.id).slice(0, 500)) : [];
			if (mine === measured) lengths = new Map(found.map(l => [l.storyId, l]));
		} catch (error) {
			if (mine === measured) showError(t("error.load"), error);
		}
	}
	const forks = $derived(lengths.size ? forksOf(story, app.parentOf, app.branchesOf, lengths) : []);
	/** Shown under one entry before "more" is pressed. */
	const FEW = 3;
	const spread = new SvelteSet<number>();
	/** Chapters that differ from how they start out: only the latest one is open. */
	const turned = new SvelteSet<string>();
	const initialSnap = untrack(() => app.collection.peekChaptersSnapshot(story.id));
	let query = $state(initialSnap?.query ?? "");
	const only = $derived(app.collection.chaptersView);
	const chapterFilter = $derived(app.collection.chapterFilter);
	let selectedBookmark = $state.raw<{ id: string; chapterSeq: string; chapterTitle: string; entryCount: number } | null>(null);
	const setOnly = (next: "all" | "branch" | "mark") => {
		app.collection.setChaptersView(next);
		if (next !== "mark") selectedBookmark = null;
	};
	const words = $derived(query.trim().toLocaleLowerCase());
	const narrowed = $derived(only !== "all" || words !== "" || chapterFilter !== null);
	const named = (fork: Fork) => fork.story.title.toLocaleLowerCase().includes(words);
	const sought = $derived({
		query: words,
		only: only === "mark" ? [...marks.keys()] : only === "branch" ? forks.map(f => f.seq) : null,
		hits: words
			? [
					...[...marks].filter(([, all]) => only !== "branch" && all.some(b => b.text.toLocaleLowerCase().includes(words))).map(([seq]) => seq),
					...(only === "all" ? Object.entries(notes.labels).filter(([, label]) => label.toLocaleLowerCase().includes(words)).map(([seq]) => seq) : []),
					...(only === "mark" ? [] : forks.filter(named).map(f => f.seq)),
				]
			: [],
		chapterSeq: chapterFilter,
	});
	const outline = createOutline(
		app,
		() => story,
		() => outline.chapters.map(c => c.seq).filter(isOpen),
		() => (narrowed ? sought : null),
		() => {
			const snap = app.collection.peekChaptersSnapshot(story.id);
			return snap ? { chapters: snap.chapterCounts, found: snap.foundCount } : null;
		},
	);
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
	const marksOf = (seq: string) => (only === "branch" ? [] : (marks.get(seq) ?? []));
	const under = (n: number) => (only === "mark" ? [] : forks.filter(f => f.at === n && (!words || only !== "branch" || named(f) || !forks.some(x => x.at === n && named(x)))));
	const inside = ({ first, entries }: Chapter) => forks.filter(f => f.at >= first && f.at < first + entries);
	/** A branch may leave at something that is no entry itself, such as a note. It still has a line of its own. */
	const whole = (section: Chapter, entries: Entry[]): Entry[] =>
		only !== "branch" ? entries : [...entries, ...inside(section).filter(f => (!words || named(f)) && !entries.some(e => e.number === f.at)).map((f, i, all) => ({ number: f.at, seq: f.seq, words: "", channel: "scene", again: all.findIndex(x => x.at === f.at) !== i })).filter(e => !e.again)].sort((a, b) => a.number - b.number);
	/** While something is looked for, every chapter that has it is open. */
	const shown = $derived.by(() => {
		const { found } = outline;
		const numbered = (found?.chapters ?? outline.chapters)
			.map((section, i) => ({ section, number: i + 1 }))
			.filter(x => chapterFilter === null || x.section.seq === chapterFilter);
		if (!found) return numbered.map(x => ({ ...x, entries: outline.entriesOf(x.section.seq).entries, more: outline.entriesOf(x.section.seq).next !== null }));
		const within = ({ first, entries }: Chapter) => (e: Entry) => e.number >= first && e.number < first + entries;
		return numbered.map(x => ({ ...x, entries: whole(x.section, found.entries.filter(within(x.section))), more: false })).filter(x => x.entries.length);
	});
	/** Where the story is read. At its end that is the last entry. */
	const reading = $derived.by(() => {
		const seq = readingAt(story.id);
		if (seq !== null) return seq;
		const last = latest === undefined ? null : outline.entriesOf(latest);
		return last && !last.next ? (last.entries.at(-1)?.seq ?? null) : null;
	});
	let list = $state<HTMLElement>();
	let restoredReturn = false;

	function scrollHost(): HTMLElement | null {
		return list?.closest<HTMLElement>("[role=tabpanel]") ?? null;
	}

	function saveReturnSnapshot() {
		app.collection.saveChaptersSnapshot({
			storyId: story.id,
			personaEpoch: app.personaEpoch,
			scrollTop: scrollHost()?.scrollTop ?? 0,
			openChapters: outline.chapters.map(c => c.seq).filter(isOpen),
			chapterCounts: outline.loadedCounts(),
			foundCount: outline.foundCount(),
			only,
			query,
			chapterFilter,
		});
	}

	function jumpTo(seq: string, text = "") {
		saveReturnSnapshot();
		app.show(story.id, seq, text);
	}

	$effect(() => {
		if (restoredReturn || !outline.loaded) return;
		const snap = app.collection.peekChaptersSnapshot(story.id);
		if (!snap) return;
		if (narrowed && !outline.found) return;
		restoredReturn = true;
		untrack(() => {
			for (const ch of outline.chapters) {
				const shouldOpen = snap.openChapters.includes(ch.seq);
				if (isOpen(ch.seq) !== shouldOpen) turn(ch.seq);
			}
			void tick().then(() => {
				const host = scrollHost();
				if (host) host.scrollTop = snap.scrollTop;
				app.collection.consumeChaptersSnapshot(story.id);
			});
		});
	});

	/** Unfolds what hides it, and reads on until it is there. */
	async function toReading() {
		setOnly("all");
		app.collection.setChapterFilter(null);
		query = "";
		const seq = readingAt(story.id);
		const home = seq === null ? outline.chapters.at(-1) : (outline.chapters.findLast(c => BigInt(c.seq) <= BigInt(seq)) ?? outline.chapters[0]);
		if (!home) return;
		if (!isOpen(home.seq)) turn(home.seq);
		await tick();
		const there = () => {
			const { entries, next } = outline.entriesOf(home.seq);
			return next === null || (seq !== null && entries.some(e => e.seq === seq));
		};
		while (!there()) await outline.more(home.seq);
		await tick();
		list?.querySelector("[aria-current=location]")?.scrollIntoView?.({ block: "center" });
	}
	let splitting = $state(false);
	async function split() {
		splitting = false;
		try {
			const { chapters } = await app.commands.chapterAutoSplitV1({ storyId: story.id, viewerIds: reader ? [reader] : [], ...app.fence() });
			showInfo(chapters.length ? t("chapters.splitDone", { count: String(chapters.length) }) : t("chapters.splitNone"));
		} catch (error) {
			showError(t("error.save"), error);
		}
		app.touch();
	}
	const views = $derived<MenuItem[]>([
		...(["all", "branch", "mark"] as const).map(value => ({ label: t(`chapters.view.${value}`), checked: only === value, run: () => setOnly(value) })),
		{ label: t("collection.toPictures"), icon: "image", separated: true, run: () => void (app.panel = "pictures") },
		{ label: t("collection.exportBook"), icon: "book", run: () => app.collection.openEpub(story, { chapterSeq: chapterFilter }) },
		{ label: t(anyOpen ? "chapters.foldAll" : "chapters.openAll"), icon: "fold", disabled: narrowed, separated: true, run: turnAll },
		{ label: t("chapters.split"), icon: "list", run: () => void (splitting = true) },
	]);
	let renaming = $state.raw<Chapter | null>(null);
	const name = (section: Chapter) => chapterName(story, section);
	const said = (b: Bookmark) => (b.text ? `"${b.text}"` : t("entry.bookmarked"));
	const menu = (section: Chapter): MenuItem[] => [
		{
			label: t("collection.chapterFilter"),
			icon: "filter",
			checked: chapterFilter === section.seq,
			run: () => app.collection.setChapterFilter(chapterFilter === section.seq ? null : section.seq),
		},
		{
			label: t("collection.addChapter"),
			icon: "book",
			run: () => app.collection.openEpub(story, { chapterSeq: section.seq }),
		},
		...chapterMenu(app, story, section.seq, () => void (renaming = section)).map((item, i) => (i === 0 ? { ...item, separated: true } : item)),
	];
	/** What an entry is asked for a name for. `after` is the one before it. */
	let naming = $state.raw<{ kind: "label" | "chapter" | "branch"; entry: Entry; after: string } | null>(null);
	const wordsOf = (entry: Entry) => notes.labels[entry.seq] ?? plain(entry.words);
	function entryMenu(entry: Entry, before: Entry | undefined): MenuItem[] {
		const ask = (kind: "label" | "chapter" | "branch") => () => void (naming = { kind, entry, after: before?.seq ?? "0" });
		return [
			{ label: t("moment.open"), icon: "target", run: () => jumpTo(entry.seq) },
			{ label: t("chapters.relabel"), icon: "edit", separated: true, run: ask("label") },
			...(notes.labels[entry.seq] ? [{ label: t("chapters.unlabel"), icon: "undo" as const, run: () => void labelEntry(app, story, entry.seq, null) }] : []),
			...(before && !narrowed ? [{ label: t("entry.chapter"), icon: "list" as const, separated: true, run: ask("chapter") }] : []),
			{ label: t("entry.branch"), icon: "branch", separated: !before || narrowed, run: ask("branch") },
		];
	}
	function finish(name: string) {
		const { kind, entry, after } = naming!;
		naming = null;
		if (kind === "label") void labelEntry(app, story, entry.seq, name);
		else if (kind === "chapter") void startChapter(app, story, after, name);
		else void app.split(story.id, "branch", { seq: entry.seq, title: name });
	}
	function selectBookmark(mark: Bookmark, section: Chapter) {
		const chapterTitle = name(section);
		selectedBookmark = { id: mark.id, chapterSeq: section.seq, chapterTitle, entryCount: section.entries };
		app.collection.setBookmarkNotice({ chapterSeq: section.seq, chapterTitle, entryCount: section.entries });
	}
	function addBookmarkChapter(mark: Bookmark, section: Chapter) {
		selectBookmark(mark, section);
		app.collection.openEpub(story, {
			chapterSeq: section.seq,
			fromBookmark: { chapterTitle: name(section), entryCount: section.entries },
		});
	}
	const chapterOptions = $derived([
		{ value: "", label: t("collection.allChapters") },
		...outline.chapters.map((c, i) => ({ value: c.seq, label: `${t("chapters.number", { count: String(i + 1) })} · ${name(c)}` })),
	]);
	/** One menu for all lines, because long stories have thousands of them. */
	let context = $state<ReturnType<typeof Menu>>();
	let offered = $state.raw<MenuItem[]>([]);
	function onContext(e: MouseEvent, items: MenuItem[]) {
		e.preventDefault();
		offered = items;
		context?.openAt(e.clientX, e.clientY);
	}
</script>

{#snippet fork()}<svg viewBox="0 0 20 36" preserveAspectRatio="none" aria-hidden="true"><path d="M0 0C0 14 6 18 20 18" vector-effect="non-scaling-stroke" /></svg>{/snippet}

<div class="panel">
	<div class="tools">
		<SearchField label={t("chapters.search")} bind:value={query} />
		<IconButton icon="target" label={t("chapters.toReading")} onclick={toReading} />
		<Menu label={t("chapters.views")} items={views} />
	</div>
	{#if only !== "all" || chapterFilter !== null}
		<div class="filter-bar">
			{#if only !== "all"}
				<button type="button" class="only sc-press" title={t("chapters.view.all")} aria-label="{t(`chapters.view.${only}`)}, {t('chapters.view.all')}" onclick={() => setOnly("all")}>{t(`chapters.view.${only}`)}<Icon name="close" small /></button>
			{/if}
			{#if outline.chapters.length > 0}
				<div class="chapter-picker">
					<Picker
						label={t("collection.chapterFilter")}
						value={chapterFilter ?? ""}
						options={chapterOptions}
						onchange={value => app.collection.setChapterFilter(value || null)}
					/>
				</div>
			{/if}
			<button type="button" class="only sc-press" onclick={() => (app.panel = "pictures")}>
				<Icon name="image" small />{t("collection.toPictures")}
			</button>
		</div>
	{/if}
	{#if selectedBookmark}
		<div class="bookmark-notice" role="status" data-bookmark-chapter-notice>
			<p>
				{t("collection.bookmarkChapterNotice", {
					title: selectedBookmark.chapterTitle,
					count: String(selectedBookmark.entryCount),
				})}
			</p>
		</div>
	{/if}
	<div bind:this={list}>
		{#each shown as { section, number, entries, more } (section.seq)}
			{@const open = outline.found !== null || isOpen(section.seq)}
			{@const many = inside(section).length}
			<section aria-label={name(section)}>
				<div class="chapter">
					<button type="button" class="sc-press" aria-expanded={open} disabled={narrowed} onclick={() => turn(section.seq)} oncontextmenu={e => onContext(e, menu(section))}><span class="caret" class:open><Icon name="forward" small /></span><b>{t("chapters.number", { count: String(number) })} · {name(section)}</b>{#if !open && many}<span class="many" title={t("branches.forks", { count: String(many) })}><Icon name="branch" small />{many}</span>{/if}</button>
					<Menu label={t("chapters.menu", { name: name(section) })} items={menu(section)} />
				</div>
				{#if open}
					{#if notes.banners[section.seq] && !narrowed}<div class="banner"><div data-part="chapter-picture"><Picture sha256={notes.banners[section.seq]} /></div></div>{/if}
					<ol class="tree" class:line={!narrowed}>
						{#each entries as entry, i (entry.seq)}
							{@const ways = under(entry.number)}
							{@const few = narrowed || spread.has(entry.number) ? ways : ways.slice(0, FEW)}
							<li>
								<button type="button" class="row sc-press" title={t("moment.open")} aria-current={entry.seq === reading ? "location" : undefined} onclick={() => jumpTo(entry.seq)} oncontextmenu={e => onContext(e, entryMenu(entry, entries[i - 1]))}><i class="dot" data-free></i><span class="number">#{entry.number}</span><span class="words">{wordsOf(entry)}</span>{#if entry.channel !== "scene"}<Icon name="phone" small />{/if}</button>
								{#each marksOf(entry.seq) as mark (mark.id)}
									<div class="mark" class:picked={selectedBookmark?.id === mark.id}>
										<button
											type="button"
											class="sc-press"
											title={t("moment.open")}
											aria-pressed={selectedBookmark?.id === mark.id}
											onclick={() => {
												selectBookmark(mark, section);
												jumpTo(mark.seq, mark.text);
											}}
										>
											<Icon name="bookmark" small />
											<span class="words">{said(mark)}</span>
										</button>
										<IconButton icon="book" label={t("collection.addChapter")} onclick={() => addBookmarkChapter(mark, section)} />
										<IconButton icon="close" label={t("side.delete", { name: said(mark) })} onclick={() => viewerId && app.marks.remove(story.id, viewerId, mark.id)} />
									</div>
								{/each}
								{#each few as way (way.story.id)}
									<button type="button" class="row side sc-press" title={t(way.origin ? "branches.origin" : "branches.open", { name: way.story.title })} onclick={() => app.router.go({ page: "story", id: way.story.id })}>{@render fork()}<i class="dot"></i><span class="words">{way.story.title}</span>{#if way.origin}<small>{t("branches.from")}</small>{/if}</button>
								{/each}
								{#if ways.length > few.length}<button type="button" class="row side more sc-press" onclick={() => spread.add(entry.number)}>{@render fork()}{t("branches.more", { count: String(ways.length - few.length) })}</button>{/if}
							</li>
						{/each}
						{#if !section.entries}<li class="none">{t("chapters.empty")}</li>{/if}
					</ol>
					{#if more}<div class="next"><Button onclick={() => outline.more(section.seq)}>{t("library.moreImages")}</Button></div>{/if}
				{/if}
			</section>
		{:else}
			{#if outline.loaded}<p class="none">{t(only === "branch" && !forks.length ? "branches.none" : outline.found ? "common.noMatch" : "story.empty")}</p>{/if}
		{/each}
		{#if outline.found?.next}<div class="next"><Button onclick={outline.moreFound}>{t("library.moreImages")}</Button></div>{/if}
	</div>
</div>

<Menu bind:this={context} unseen label={t("chapters.entryMenu")} items={offered} />
{#if naming}
	{@const { kind, entry } = naming}
	<NameDialog title={t(kind === "label" ? "chapters.relabel" : `entry.${kind}`)} label={t(kind === "label" ? "chapters.label" : kind === "chapter" ? "chapters.title" : "providers.name")} value={kind === "label" ? wordsOf(entry) : ""} onsave={finish} onclose={() => (naming = null)} />
{/if}
{#if splitting}
	<Dialog title={t("chapters.split")} onclose={() => (splitting = false)}>
		<p>{t("chapters.splitBody")}</p>
		<div class="actions"><Button onclick={() => (splitting = false)}>{t("common.cancel")}</Button><Button look="primary" onclick={split}>{t("chapters.splitNow")}</Button></div>
	</Dialog>
{/if}
{#if renaming}
	{@const { seq } = renaming}
	<NameDialog title={t("chapters.rename")} label={t("chapters.title")} value={name(renaming)} onsave={next => (void renameChapter(app, story, seq, next), (renaming = null))} onclose={() => (renaming = null)} />
{/if}

<style>
	.panel {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-8) var(--panel-end, var(--space-12)) var(--space-20) var(--space-12);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.tools > :global(button:last-of-type),
	.chapter > :global(button:last-of-type:not(:first-child)) {
		margin-right: calc(-1 * var(--bleed-icon));
	}
	.tools > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	.filter-bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
	}
	.chapter-picker {
		flex: 1;
		min-width: var(--width-tile-small);
	}
	.bookmark-notice {
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
	}
	.bookmark-notice p {
		color: inherit;
		font: var(--text-caption);
	}
	.only {
		--press-rest: var(--color-card);
		display: inline-flex;
		align-items: center;
		align-self: flex-start;
		gap: var(--space-4);
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-round);
		font: var(--text-caption);
	}
	.chapter {
		display: flex;
		align-items: center;
	}
	.chapter > button {
		display: flex;
		flex: 1;
		align-items: center;
		min-width: 0;
		min-height: var(--height-property);
		border-radius: var(--radius-control);
		text-align: left;
	}
	/* Being unfolded is not being chosen. */
	.chapter > button[aria-expanded="true"] {
		background-color: transparent;
		color: inherit;
	}
	.caret {
		display: inline-flex;
		flex: 0 0 var(--space-24);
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
	b {
		flex: 1;
		font: var(--text-body-medium);
	}
	.many {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		padding: 0 var(--space-8);
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.banner {
		padding: var(--space-4) 0 var(--space-8);
	}
	.banner > div {
		position: relative;
		overflow: hidden;
		border-radius: var(--radius-control);
	}
	.banner :global(img) {
		display: block;
		width: 100%;
		height: var(--size-face);
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	/* One trunk from the arrow of the chapter down, and the other ways bend off from it. */
	.tree {
		--trunk: var(--space-8);
		--lane: var(--space-20);
		position: relative;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.line::before {
		position: absolute;
		z-index: var(--layer-art);
		top: 0;
		bottom: 0;
		left: var(--trunk);
		border-left: var(--stroke-thick) solid var(--color-line-strong);
		transform: translateX(-50%);
		content: "";
		pointer-events: none;
	}
	/* Long stories have thousands of these. */
	li {
		content-visibility: auto;
		contain-intrinsic-height: auto var(--height-row);
	}
	.row {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: calc(100% + var(--space-8));
		min-height: var(--height-row);
		margin-right: calc(-1 * var(--space-8));
		padding: 0 var(--space-8) 0 calc(var(--trunk) + var(--space-16));
		border-radius: var(--radius-control);
		text-align: left;
	}
	.row > .words {
		flex: 1;
	}
	.row > :global(.icon) {
		flex-shrink: 0;
		color: var(--color-text-soft);
	}
	.dot {
		position: absolute;
		z-index: var(--layer-content);
		top: 50%;
		left: var(--at, var(--trunk));
		width: var(--space-8);
		height: var(--space-8);
		border-radius: var(--radius-round);
		background-color: var(--color-line-strong);
		transform: translate(-50%, -50%);
	}
	[aria-current] > .dot {
		width: var(--space-12);
		height: var(--space-12);
		background-color: var(--color-text);
	}
	.number,
	small {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.side {
		--at: calc(var(--trunk) + var(--lane));
		padding-left: calc(var(--at) + var(--space-16));
	}
	.more {
		--press-ink: var(--color-text-faint);
		font: var(--text-caption);
	}
	.mark {
		display: flex;
		align-items: center;
		padding-left: calc(var(--trunk) + var(--space-16));
		border-radius: var(--radius-control);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.mark.picked {
		background-color: var(--color-accent-soft);
		color: var(--color-text);
	}
	.mark > button:first-child {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-6);
		min-width: 0;
		min-height: var(--height-pill);
		border-radius: var(--radius-control);
		text-align: left;
	}
	svg {
		position: absolute;
		top: 0;
		left: var(--trunk);
		width: var(--lane);
		height: 100%;
		overflow: visible;
		fill: none;
		stroke: var(--color-line-strong);
		stroke-width: var(--stroke-thick);
		pointer-events: none;
	}
	.tree:not(.line) svg {
		display: none;
	}
	.next {
		display: flex;
		justify-content: center;
		padding: var(--space-8);
	}
	.none {
		padding: var(--space-8);
		color: var(--color-text-soft);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
