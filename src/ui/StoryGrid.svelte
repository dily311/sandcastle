<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { isPinned } from "$/app/people";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import StoryCardMenu from "$/app/StoryCardMenu.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import StoryCover from "./StoryCover.svelte";
	import { ago } from "./time";

	let { stories, menus = false }: { stories: Story[]; menus?: boolean } = $props();
	const app = useApp();
	const cards: Record<string, StoryCardMenu> = $state({});

	$effect(() => app.loadPreviews(stories));
</script>

<ul>
	{#each stories as story (story.id)}
		<li oncontextmenu={e => cards[story.id]?.onContext(e)}>
			<StoryCover {story} />
			<div class="head">
				<h3>
					<!-- Covers the card, under the menu. -->
					<a
						href={href({ page: "story", id: story.id })}
						onclick={e => {
							if (e.ctrlKey || e.metaKey || e.shiftKey) return;
							e.preventDefault();
							app.router.go({ page: "story", id: story.id });
						}}>{story.title}</a
					>
				</h3>
				{#if isPinned(story)}<Icon name="pin" small />{/if}
				{#if menus}<span class="menu"><StoryCardMenu bind:this={cards[story.id]} {story} /></span>{/if}
			</div>
			<p>{app.preview(story.id) || t("stories.empty")}</p>
			<small>{#if story.id === app.lastStory}<span class="last">{t("stories.last")}</span>{/if}{ago(Number(story.updatedAtMs), language())}</small>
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
		overflow: hidden;
		font: var(--text-body-medium);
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
		display: flex;
		flex-wrap: wrap;
		gap: 0 var(--space-8);
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	.last {
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
</style>
