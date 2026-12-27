<script lang="ts">
	import { isFavorite } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href, type Route } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import StoryCover from "$/ui/StoryCover.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";
	import { ago } from "$/ui/time";

	const app = useApp();
	/** The story that was read last, or the newest. */
	const story = $derived(app.stories.find(s => s.id === app.lastStory) ?? app.stories[0]);
	const others = $derived(app.stories.filter(s => s !== story).slice(0, 6));
	const favorites = $derived(app.people.filter(p => p.kind === "character" && isFavorite(p)).toSorted((a, b) => byName(a.name, b.name)));
	$effect(() => {
		if (story) app.loadPreviews([story]);
	});
	const follow = (e: MouseEvent, route: Route) => {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		app.router.go(route);
	};
</script>

{#if story}
	{@const route = { page: "story" as const, id: story.id }}
	<div class="home">
		<section aria-label={t("home.last")}>
			<a class="last" href={href(route)} onclick={e => follow(e, route)}>
				<StoryCover {story} />
				<span class="words"><b>{story.title}</b><span class="preview">{app.preview(story.id)}</span><small>{ago(Number(story.updatedAtMs), language())}</small></span>
			</a>
		</section>
		{#if favorites.length}
			<section>
				<h2>{t("home.favorites")}</h2>
				<div class="people">
					{#each favorites as person (person.id)}
						{@const to = { page: "characters" as const, id: person.id }}
						<a href={href(to)} onclick={e => follow(e, to)}><Face {person} size="var(--size-face)" shape="circle" /><span>{person.name}</span></a>
					{/each}
				</div>
			</section>
		{/if}
		{#if others.length}
			<section>
				<h2>{t("stories.recent")}</h2>
				<StoryGrid stories={others} />
			</section>
		{/if}
	</div>
{:else if app.loaded}
	<EmptyState title={t("stories.none")} body={t("home.firstBody")}>
		<div class="start"><Button look="primary" onclick={() => app.newStory()}><Icon name="plus" small />{t("stories.new")}</Button><Button onclick={() => app.router.go({ page: "characters" })}>{t("nav.characters")}</Button></div>
	</EmptyState>
{/if}

<style>
	.home {
		display: flex;
		flex-direction: column;
		gap: var(--space-section);
		width: 100%;
		max-width: calc(var(--width-page) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-12) var(--space-page) var(--space-64);
	}
	h2 {
		margin-bottom: var(--space-heading);
		color: var(--color-label);
		font: var(--text-section);
	}
	/* The words stand on the picture, over the dark side of it. */
	.last {
		position: relative;
		display: flex;
		align-items: flex-end;
		min-height: var(--height-banner);
		overflow: hidden;
		border-radius: var(--radius-card);
	}
	.last > :global(.cover) {
		position: absolute;
		inset: 0;
		height: 100%;
		border-radius: 0;
	}
	.last > :global(.cover svg) {
		width: 50%;
		margin-left: 50%;
	}
	.words {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		width: 100%;
		min-width: 0;
		padding: var(--space-20);
	}
	.last:has(:global(.cover img)) {
		color: var(--color-on-picture);
	}
	.last:has(:global(.cover img))::before {
		position: absolute;
		z-index: var(--layer-content);
		inset: 0;
		background-image: linear-gradient(75deg, var(--color-picture-shade), var(--color-picture-tint) 48%, transparent 72%);
		content: "";
	}
	.words b {
		font: var(--text-page);
	}
	.words small {
		color: inherit;
	}
	.preview {
		display: -webkit-box;
		max-width: 36rem;
		overflow: hidden;
		font: var(--text-story);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 3;
		line-clamp: 3;
	}
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-16);
	}
	.people a {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-4);
		width: 5rem;
		font: var(--text-body);
	}
	.people span {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.start {
		display: flex;
		gap: var(--space-8);
	}
</style>
