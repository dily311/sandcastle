<script lang="ts">
	import { drop } from "$/app/drop";
	import type { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import type { Shape } from "$/app/shape.svelte";
	import { isPinned } from "$/app/people";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import StoryCardMenu from "$/app/StoryCardMenu.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import StoryCover from "./StoryCover.svelte";
	import { ago } from "./time";

	/** While `picked` is given, a press marks a story instead of opening it. */
	let { stories, menus = false, shape = { layout: "cards", size: "medium", words: true }, tile = null, picked = null }: { stories: Story[]; menus?: boolean; shape?: Shape; tile?: string | null; picked?: SvelteSet<string> | null } = $props();
	const app = useApp();
	async function cover(id: string, [file]: File[]) {
		const sha = await app.savePicture(file);
		if (sha) await app.setCover(id, sha);
	}
	const cards: Record<string, StoryCardMenu> = $state({});

	$effect(() => app.loadPreviews(stories));
</script>

<ul class={shape.layout} style:--width-tile={tile}>
	{#each stories as story (story.id)}
		<li class:picked={picked?.has(story.id)} oncontextmenu={e => cards[story.id]?.onContext(e)} {@attach menus && !picked && drop("image/*", files => cover(story.id, files), { one: true })}>
			<StoryCover {story} />
			<div class="head">
				<h3>
					<!-- Covers the card, under the menu. -->
					<a
						href={href({ page: "story", id: story.id })}
						aria-pressed={picked ? picked.has(story.id) : undefined}
						role={picked ? "button" : undefined}
						onclick={e => {
							if (picked) {
								e.preventDefault();
								return void (picked.has(story.id) ? picked.delete(story.id) : picked.add(story.id));
							}
							if (e.ctrlKey || e.metaKey || e.shiftKey) return;
							e.preventDefault();
							app.router.go({ page: "story", id: story.id });
						}}>{story.title}</a
					>{#if isPinned(story)}<Icon name="pin" small />{/if}
				</h3>
				{#if menus && !picked}<span class="menu"><StoryCardMenu bind:this={cards[story.id]} {story} /></span>{/if}
			</div>
			{#if shape.words}<p>{app.preview(story.id) || t("stories.empty")}</p>{/if}
			<small>{ago(Number(story.updatedAtMs), language())}</small>
		</li>
	{/each}
</ul>

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--width-tile)), 1fr));
		align-items: start;
		gap: var(--space-24) var(--space-16);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		min-width: 0;
	}
	/* One line each: the picture, the name over the words, when, and the menu. The edge of a line is
	   outside the column, so that what it shows stands where the tools above begin and end. */
	.list {
		grid-template-columns: minmax(0, 1fr);
		gap: 0;
		margin: 0 calc(-1 * var(--space-8));
	}
	.list li {
		display: grid;
		grid-template-columns: var(--size-app) minmax(0, 1fr) auto var(--height-control-small);
		align-items: center;
		gap: 0 var(--space-12);
		padding: var(--space-8);
		border-radius: var(--radius-control);
	}
	.list li:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.list li > :global(.cover) {
		font: var(--text-section);
		grid-row: 1 / 3;
		border-radius: var(--radius-control);
	}
	.list .head {
		display: contents;
	}
	.list h3 {
		grid-column: 2;
	}
	.list p {
		grid-row: 2;
		grid-column: 2;
		-webkit-line-clamp: 1;
		line-clamp: 1;
	}
	.list small {
		grid-row: 1 / 3;
		grid-column: 3;
	}
	.list .menu {
		justify-self: end;
		grid-row: 1 / 3;
		grid-column: 4;
	}
	.picked a::after {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: var(--stroke-thick);
	}
	li:hover > :global(.cover) {
		opacity: var(--opacity-hover);
	}
	a::after {
		position: absolute;
		inset: 0;
		border-radius: var(--radius-card);
		content: "";
	}
	a:focus-visible {
		outline: 0;
	}
	a:focus-visible::after {
		outline: var(--stroke-focus) solid var(--color-focus);
		outline-offset: var(--stroke-focus);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--space-24);
		margin-top: var(--space-8);
	}
	h3 {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: var(--space-6);
		font: var(--text-body-medium);
	}
	h3 > a {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	/* The dots end where the picture ends. */
	.menu {
		--height-control: var(--height-control-small);
		position: relative;
		z-index: var(--layer-content);
		flex: none;
		margin-right: calc(-1 * var(--bleed-icon-small));
	}
	p {
		display: -webkit-box;
		overflow: hidden;
		color: var(--color-text-soft);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	small {
		display: block;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
</style>
