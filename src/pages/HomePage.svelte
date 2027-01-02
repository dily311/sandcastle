<script lang="ts">
	import type { Snippet } from "svelte";
	import { assetsOf, isFavorite } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href, type Route } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import StoryCardMenu from "$/app/StoryCardMenu.svelte";
	import { createToday } from "$/app/today.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Heading from "$/ui/Heading.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Page from "$/ui/Page.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { hueOf } from "$/ui/seed";
	import StoryGrid from "$/ui/StoryGrid.svelte";
	import { ago } from "$/ui/time";

	const app = useApp();
	/** The story that was read last, or the newest. */
	const story = $derived(app.stories.find(s => s.id === app.lastStory) ?? app.stories[0]);
	const picture = $derived(story && assetsOf(story).background);
	const favorites = $derived(app.people.filter(p => p.kind === "character" && isFavorite(p)).toSorted((a, b) => byName(a.name, b.name)));
	const daily = $derived(app.dailyOf(app.phoneHolder?.id));
	const today = createToday(app, () => daily);
	const FEW = 3;
	/** As many as one line holds. */
	let columns = $state(6);
	const measured = (box: HTMLElement) => {
		if (typeof ResizeObserver === "undefined") return;
		const watch = new ResizeObserver(() => {
			const line = box.querySelector("ul");
			if (line) columns = Math.max(1, getComputedStyle(line).gridTemplateColumns.split(" ").length);
		});
		watch.observe(box);
		return () => watch.disconnect();
	};
	$effect(() => {
		if (story) app.loadPreviews([story]);
	});
	const follow = (e: MouseEvent, route: Route) => {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		app.router.go(route);
	};
</script>

{#snippet more(label: string, page: "phone" | "characters" | "stories")}<IconButton icon="forward" {label} onclick={() => app.router.go({ page })} />{/snippet}
{#snippet card(title: string, label: string, none: string, some: boolean, children: Snippet)}
	<section class="card" aria-label={title}>
		<Heading {title}>{@render more(label, "phone")}</Heading>
		{#if some}<ul>{@render children()}</ul>{:else}<p class="none">{none}</p>{/if}
	</section>
{/snippet}
{#snippet texts()}
	{#each today.texts.slice(0, FEW) as text (text.channel)}
		<li><button type="button" class="sc-press" onclick={() => daily && app.openPhone(daily.id, text.channel)}>{#if text.person}<Face person={text.person} size="var(--size-avatar-item)" shape="circle" />{/if}<span class="who"><b>{text.name}</b><small>{text.body}</small></span><small class="unread" aria-label={t("phone.unread", { count: String(text.count) })}>{text.count}</small></button></li>
	{/each}
{/snippet}
{#snippet plans()}
	{#each today.plans.slice(0, FEW) as plan (plan.id)}
		<li><div><time>{plan.time}</time><span class="who"><b>{plan.what || t(`life.${plan.status}`)}</b><small>{plan.who}</small></span></div></li>
	{/each}
{/snippet}

{#if story}
	{@const route = { page: "story" as const, id: story.id }}
	<Page>
		<div class="top">
			<section class="last" class:plain={!picture} aria-label={t("home.last")} style:--tone="var(--color-{hueOf(story.id)}-soft)" style:--ink="var(--color-{hueOf(story.id)}-text)">
				{#if picture}<Picture sha256={picture} />{/if}
				<span class="corner"><StoryCardMenu {story} /></span>
				<div class="words">
					<h1>{story.title}</h1>
					<blockquote>{app.preview(story.id)}</blockquote>
					<p>{ago(Number(story.updatedAtMs), language())}</p>
					<a class="sc-press" data-tone="accent" aria-label={t("home.goOn", { title: story.title })} href={href(route)} onclick={e => follow(e, route)}><Icon name="forward" />{t("home.continue")}</a>
				</div>
			</section>
			<div class="side">
				{@render card(t("home.texts"), t("home.allTexts"), t("home.noTexts"), today.texts.length > 0, texts)}
				{@render card(t("home.plans"), t("home.allPlans"), t("home.noPlans"), today.plans.length > 0, plans)}
			</div>
		</div>
		{#if favorites.length}
			<section aria-label={t("home.favorites")}>
				<Heading title={t("home.favorites")}>{@render more(t("home.allCharacters"), "characters")}</Heading>
				<div class="people">
					{#each favorites as person (person.id)}
						{@const to = { page: "characters" as const, id: person.id }}
						<a href={href(to)} onclick={e => follow(e, to)}><Face {person} size="var(--size-face)" shape="circle" /><span>{person.name}</span></a>
					{/each}
				</div>
			</section>
		{/if}
		<!-- One story is already the one above. -->
		{#if app.stories.length > 1}
			<section aria-label={t("nav.stories")} {@attach measured}>
				<Heading title={t("nav.stories")}>{@render more(t("home.allStories"), "stories")}</Heading>
				<StoryGrid stories={app.stories.slice(0, columns)} menus />
			</section>
		{/if}
	</Page>
{:else if app.loaded}
	<EmptyState title={t("stories.none")} body={t("home.firstBody")}>
		<div class="start"><Button look="primary" onclick={() => app.newStory()}><Icon name="plus" small />{t("stories.new")}</Button><Button onclick={() => app.router.go({ page: "characters" })}>{t("nav.characters")}</Button></div>
	</EmptyState>
{/if}

<style>
	.top {
		display: grid;
		grid-template-columns: minmax(0, 1fr) var(--width-popover);
		gap: var(--space-24);
	}
	.top:not(:last-child),
	section:not(.last, .card, :last-child) {
		margin-bottom: calc(var(--space-section) - var(--space-4));
	}
	/* The words stand on the picture, over the dark side of it. */
	.last {
		position: relative;
		display: flex;
		align-items: flex-end;
		min-height: var(--height-hero);
		overflow: hidden;
		border-radius: var(--radius-card);
		color: var(--color-on-picture);
	}
	/* Without a picture the words start at the top, and the box is as tall as they are. */
	.plain {
		align-items: flex-start;
		min-height: 0;
		background-color: var(--tone);
		color: var(--ink);
	}
	.plain .words {
		padding-right: calc(var(--space-12) * 2 + var(--height-control));
	}
	.last > :global(img) {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
		object-position: 70% 50%;
	}
	.last:not(.plain)::before {
		position: absolute;
		z-index: var(--layer-content);
		inset: 0;
		background-image: linear-gradient(75deg, var(--color-picture-shade), var(--color-picture-tint) 48%, transparent 72%);
		content: "";
	}
	.corner {
		position: absolute;
		z-index: var(--layer-bar);
		top: var(--space-12);
		right: var(--space-12);
		border-radius: var(--radius-control);
	}
	.last:not(.plain) .corner {
		background-color: var(--color-picture-tint);
		--color-text-soft: var(--color-on-picture);
	}
	.words {
		position: relative;
		z-index: var(--layer-content);
		min-width: 0;
		padding: var(--space-20);
	}
	h1 {
		font: var(--text-page);
	}
	blockquote {
		display: -webkit-box;
		max-width: var(--width-dialog);
		margin: var(--space-4) 0 0;
		overflow: hidden;
		font: var(--text-story);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	.words p {
		padding: var(--space-4) 0 var(--space-16);
	}
	.words a {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--height-button);
		padding: 0 var(--space-16);
		border-radius: var(--radius-control);
	}
	/* Cards are as tall as what they hold, also when there is nothing in them. */
	.side {
		display: grid;
		grid-auto-rows: min-content;
		align-content: start;
		gap: var(--space-16);
	}
	.card {
		min-width: 0;
		padding: var(--space-10) var(--space-16) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.card ul {
		margin: 0 calc(-1 * var(--space-6));
		padding: 0;
		list-style: none;
	}
	.card li > * {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		width: 100%;
		min-height: var(--height-item);
		padding: 0 var(--space-6);
		border-radius: var(--radius-control);
		text-align: left;
	}
	.who {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.who > * {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.who b {
		font: var(--text-body-medium);
	}
	small,
	.none {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	time {
		width: var(--width-number);
		color: var(--color-text-soft);
		font-variant-numeric: tabular-nums;
	}
	.unread {
		display: grid;
		place-items: center;
		min-width: var(--size-avatar-small);
		height: var(--size-avatar-small);
		padding: 0 var(--space-6);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
		color: var(--color-on-accent);
		font: var(--text-caption-strong);
	}
	.people {
		display: flex;
		gap: var(--space-8);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.people a {
		flex: none;
		width: var(--size-face);
		font: var(--text-caption);
		text-align: center;
	}
	.people a > span:last-child {
		display: block;
		margin-top: var(--space-6);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.start {
		display: flex;
		gap: var(--space-8);
	}
	:global(:root:is([data-size="small"], [data-size="medium"], [data-size="large"])) .top {
		grid-template-columns: minmax(0, 1fr);
	}
	:global(:root[data-size="large"]) .side {
		grid-template: auto / 1fr 1fr;
	}
	:global(:root:is([data-size="small"], [data-size="medium"])) .side {
		grid-template-rows: auto;
	}
</style>
