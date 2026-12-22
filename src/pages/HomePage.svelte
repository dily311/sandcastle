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
						<a href={href(to)} onclick={e => follow(e, to)}><Face {person} size="4rem" /><span>{person.name}</span></a>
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
		gap: var(--space-8);
		width: 100%;
		max-width: 60rem;
		margin: 0 auto;
		padding: var(--space-4) var(--space-5) var(--space-8);
	}
	h2 {
		margin-bottom: var(--space-4);
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
	.last {
		display: grid;
		grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	.last:hover {
		background: var(--bg-hover);
	}
	.last > :global(div) {
		height: 13rem;
	}
	.words {
		display: flex;
		flex-direction: column;
		justify-content: center;
		gap: var(--space-2);
		min-width: 0;
		padding: var(--space-5) var(--space-6);
	}
	.words b {
		font-size: var(--fs-section-heading);
		font-weight: var(--fw-heavy);
	}
	.preview {
		display: -webkit-box;
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 4;
		line-clamp: 4;
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
	.people a {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-1);
		width: 5rem;
		font-size: var(--fs-secondary);
	}
	.people span {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.start {
		display: flex;
		gap: var(--space-2);
	}
	@media (max-width: 900px) {
		.last {
			grid-template-columns: minmax(0, 1fr);
		}
		.last > :global(div) {
			height: 9rem;
		}
		.words {
			padding: var(--space-4);
		}
	}
</style>
