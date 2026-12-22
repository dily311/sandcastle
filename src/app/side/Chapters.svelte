<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { moment as when } from "$/ui/time";
	import { chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import { removeBanner, removeChapter, renameChapter } from "./chapters";
	import { createChronicle } from "./chronicle.svelte";
	import { plain, type Section } from "./moments";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	const notes = $derived(chapterNotesOf(story));
	/** The latest chapter is open until another one is picked. */
	let picked = $state<string | null | undefined>(undefined);
	const open = $derived(picked === undefined ? chronicle.sections.at(-1)?.seq : picked);
	let renaming = $state.raw<Section | null>(null);

	const reader = $derived(app.readerOf(story.id));
	const bookmarks = $derived(app.marks.of(story.id));
	const wordsOf = (seq: string) => plain(chronicle.events.find(e => e.seq === seq)?.body ?? "");
	const name = (section: Section) => section.title || t("chapters.opening");
	const menu = (section: Section): MenuItem[] => [
		...(section.seq === "0" ? [] : [{ label: t("stories.rename"), icon: "edit" as const, run: () => void (renaming = section) }]),
		...(notes.banners[section.seq] ? [{ label: t("chapters.noBanner"), icon: "image" as const, run: () => void removeBanner(app, story, section.seq) }] : []),
		...(section.seq === "0" ? [] : [{ label: t("chapters.remove"), icon: "trash" as const, danger: true, run: () => void removeChapter(app, story, section.seq) }]),
	];
</script>

<Panel>
	<div class="list">
		{#each chronicle.sections as section, i (section.seq)}
			{@const first = section.moments[0]}
			<article class:open={open === section.seq} aria-label={name(section)}>
				<div class="head">
					<button type="button" aria-expanded={open === section.seq} onclick={() => (picked = open === section.seq ? null : section.seq)}>
						<Icon name="forward" small /><span class="number">{i + 1}</span><span class="name">{name(section)}</span>
					</button>
					{#if menu(section).length}<Menu label={t("chapters.menu", { name: name(section) })} items={menu(section)} />{/if}
				</div>
				{#if open === section.seq}
					<div class="body">
						{#if notes.banners[section.seq]}<div class="banner"><Picture sha256={notes.banners[section.seq]} /></div>{/if}
						{#if first}<p class="note time"><Icon name="clock" small />{when(first.from, language())} – {when(section.moments.at(-1)!.to, language())}</p>{/if}
						{#if section.moments.length}
							<ol>
								{#each section.moments as moment, n (moment.seq)}
									<li><button type="button" class="moment" title={t("moment.open")} onclick={() => app.show(story.id, moment.seq)}><b>{n + 1}</b><span>{moment.title}</span>{#if moment.channel !== "scene"}<Icon name="phone" small />{/if}</button></li>
								{/each}
							</ol>
						{:else}
							<p class="note">{t("chapters.empty")}</p>
						{/if}
					</div>
				{/if}
			</article>
		{:else}
			{#if chronicle.loaded}<p class="note">{t("story.empty")}</p>{/if}
		{/each}
	</div>
	{#if bookmarks.length}
		<section aria-label={t("chapters.bookmarks")}>
			<h2>{t("chapters.bookmarks")}</h2>
			{#each bookmarks as bookmark (bookmark.id)}
				<div class="bookmark">
					<button type="button" class="moment" title={t("moment.open")} onclick={() => app.show(story.id, bookmark.seq, bookmark.text)}><Icon name="bookmark" small /><span>{bookmark.text || wordsOf(bookmark.seq)}</span></button>
					<IconButton icon="close" label={t("side.delete", { name: bookmark.text || wordsOf(bookmark.seq) })} onclick={() => reader && app.marks.remove(story.id, reader, bookmark.id)} />
				</div>
			{/each}
		</section>
	{/if}
</Panel>

{#if renaming}
	{@const { seq, title } = renaming}
	<NameDialog title={t("stories.rename")} label={t("chapters.title")} value={title} onsave={name => ((renaming = null), void renameChapter(app, story, seq, name))} onclose={() => (renaming = null)} />
{/if}

<style>
	.list,
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	article {
		border-radius: var(--radius-sm);
	}
	.open {
		background: var(--bg-main);
	}
	.head {
		display: flex;
		align-items: center;
	}
	.head > button {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		min-height: 2.5rem;
		padding: 0 var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	.head > button:hover,
	.moment:hover {
		background: var(--bg-hover);
	}
	.head > button > :global(svg) {
		flex-shrink: 0;
		color: var(--text-secondary);
	}
	.open .head > button > :global(svg) {
		transform: rotate(90deg);
	}
	.number {
		display: grid;
		flex-shrink: 0;
		place-items: center;
		width: 1.25rem;
		height: 1.25rem;
		border-radius: 0.375rem;
		background: var(--bg-active);
		font-size: var(--fs-caption);
	}
	.name {
		flex: 1;
		overflow: hidden;
		font-size: var(--fs-secondary);
		font-weight: var(--fw-bold);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.body {
		padding: 0 var(--space-3) var(--space-3);
	}
	.banner :global(img) {
		width: 100%;
		height: 5rem;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	.time {
		display: flex;
		align-items: center;
		gap: 0.375rem;
	}
	.bookmark {
		display: flex;
		align-items: center;
	}
	.bookmark .moment {
		flex: 1;
		min-width: 0;
	}
	section {
		--space-3: 0.25rem;
	}
	ol {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.moment b {
		flex-shrink: 0;
		min-width: 1.25rem;
		font-size: var(--fs-caption);
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
	.moment {
		display: flex;
		width: 100%;
		align-items: center;
		gap: var(--space-2);
		min-height: 2rem;
		padding: 0 var(--space-2);
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.moment :global(svg) {
		flex-shrink: 0;
	}
	.moment span {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
