<script lang="ts">
	import { byName, createStoryView } from "$/app/listing.svelte";
	import { isFavorite } from "$/app/people";
	import type { Route } from "$/app/router.svelte";
	import { href } from "$/app/router.svelte";
	import { lastWords } from "$/app/side/moments";
	import { useApp } from "$/app/state.svelte";
	import { type Asking, storyItems } from "$/app/storyActions";
	import StoryDialogs from "$/app/StoryDialogs.svelte";
	import StoryTiles from "$/app/StoryTiles.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Badge from "$/ui/Badge.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import FilterMenu from "$/ui/FilterMenu.svelte";
	import Fold from "$/ui/Fold.svelte";
	import HeroCard from "$/ui/HeroCard.svelte";
	import HomeLayout from "$/ui/HomeLayout.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListRow from "$/ui/ListRow.svelte";
	import Menu from "$/ui/Menu.svelte";
	import NewsGroup from "$/ui/NewsGroup.svelte";
	import Page from "$/ui/Page.svelte";
	import SectionHead from "$/ui/SectionHead.svelte";
	import Shelf from "$/ui/Shelf.svelte";
	import ShowMore from "$/ui/ShowMore.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import TimeRow from "$/ui/TimeRow.svelte";
	import Toolbar from "$/ui/Toolbar.svelte";
	import { ago } from "$/ui/time";

	const app = useApp();
	const LOOK = "sandcastle.homeLook";
	const PAGE = 60;
	/** Of each group, until more are asked for. */
	const FEW = 5;
	const NEWS = 3;
	let look = $state<"cards" | "rows">(localStorage.getItem(LOOK) === "rows" ? "rows" : "cards");
	let query = $state("");
	let shown = $state<Record<string, number>>({});
	let asking = $state.raw<Asking | null>(null);
	const view = createStoryView(app, "sandcastle.homeList", () => query);

	/** The story that was read last, or the newest. */
	const story = $derived(app.stories.find(s => s.id === app.lastStory) ?? app.stories[0]);
	const favorites = $derived(app.people.filter(p => p.kind === "character" && isFavorite(p)).toSorted((a, b) => byName(a.name, b.name)));
	const letters = $derived(app.inbox.letters.slice(0, NEWS));
	const today = $derived(app.inbox.today.slice(0, NEWS));
	const cover = $derived(story && app.coverOf(story));
	let url = $state<string | null>(null);
	let chapter = $state("");
	$effect(() => {
		url = null;
		if (!cover) return;
		let current = true;
		void app.pictures.url(cover).then(found => current && (url = found));
		return () => (current = false);
	});
	$effect(() => {
		chapter = "";
		if (!story) return;
		app.loadPreviews([story]);
		let current = true;
		app.commands.chapterListV1(story.id, []).then(
			list => {
				const last = list.at(-1);
				// What came before the first one that was begun is a chapter too.
				if (current && last) chapter = [t("chapters.number", { count: String(list.length + Number(list[0].afterSeq !== "0")) }), last.title].filter(Boolean).join(", ");
			},
			() => {},
		);
		return () => (current = false);
	});
	$effect(() => {
		if (query) app.loadPreviews(app.stories);
	});
	function turn() {
		look = look === "cards" ? "rows" : "cards";
		localStorage.setItem(LOOK, look);
	}
	const go = (route: Route) => () => app.router.go(route);
	const follow = (route: Route) => (e: MouseEvent) => {
		if (e.ctrlKey || e.metaKey || e.shiftKey) return;
		e.preventDefault();
		app.router.go(route);
	};
	const clock = (minute: number) => `${String(Math.floor(minute / 60)).padStart(2, "0")}:${String(minute % 60).padStart(2, "0")}`;
	async function bring() {
		const [id] = await app.importCards();
		if (id) app.router.go({ page: "characters", id });
	}
</script>

{#snippet tiles(id: string, list: typeof app.stories, first: number)}
	{@const most = shown[id] ?? first}
	<StoryTiles {look} stories={list.slice(0, most)} />
	<ShowMore left={list.length - most} onclick={() => (shown[id] = most + PAGE)} />
{/snippet}

{#if story}
	<Page>
		<HomeLayout>
			{#snippet hero()}
				<HeroCard label={t("home.last")} title={story.title} quote={lastWords(app.preview(story.id))} {url}>
					{#snippet details()}{#if chapter}<span>{chapter}</span>{/if}<span>{ago(Number(story.updatedAtMs), language())}</span>{/snippet}
					{#snippet action()}<Button look="primary" large onclick={go({ page: "story", id: story.id })}><Icon name="send" small />{t("home.go")}</Button>{/snippet}
					{#snippet corner()}<Menu look={url ? "photo" : "plain"} icon="dots" label={t("stories.menu", { title: story.title })} items={storyItems(app, story, next => (asking = next))} />{/snippet}
				</HeroCard>
			{/snippet}
			{#snippet news()}
				{#if letters.length}
					<NewsGroup title={t("home.letters")} more={t("home.openPhone")} onmore={go({ page: "phone" })}>
						{#each letters as letter (letter.channel)}
							<ListRow size="face" title={letter.name} detail={letter.text} onclick={() => app.openPhone(app.dailyOf(app.phoneHolder?.id)!.id, letter.channel)}>
								{#snippet picture()}<Thumb person={letter.person} name={letter.name} size="var(--face-md)" />{/snippet}
								{#snippet mark()}<Badge value={letter.count} label={t("phone.unread", { count: String(letter.count) })} />{/snippet}
							</ListRow>
						{/each}
					</NewsGroup>
				{/if}
				{#if today.length}
					<NewsGroup title={t("home.today")} more={t("home.openPhone")} onmore={go({ page: "phone" })}>
						{#each today as plan (plan.id)}<TimeRow time={clock(plan.minute)} title={plan.label} detail={plan.person?.name ?? plan.place} />{/each}
					</NewsGroup>
				{/if}
			{/snippet}
			{#if favorites.length}
				<Shelf title={t("home.favorites")} more={t("home.openPeople")} onmore={go({ page: "characters" })}>
					{#each favorites as person (person.id)}
						<a href={href({ page: "characters", id: person.id })} onclick={follow({ page: "characters", id: person.id })}><Thumb {person} shape="portrait" /><span>{person.name}</span></a>
					{/each}
				</Shelf>
			{/if}
		</HomeLayout>
		<section aria-label={t("stories.section")}>
			<SectionHead title={t("stories.section")} count={view.found.length} />
			<Toolbar label={t("stories.search")} bind:query>
				{#snippet start()}<IconButton icon={look === "cards" ? "list" : "grid"} label={t(look === "cards" ? "stories.asList" : "stories.asCards")} onclick={turn} />{/snippet}
				<FilterMenu label={t("stories.filter")} settings={view.settings} onreset={view.onreset} />
			</Toolbar>
			{#each view.groups as group (group.id)}
				<Fold large title={group.name} count={group.stories.length} open={view.isOpen(group.id)} onturn={() => view.turn(group.id)}>{@render tiles(`in:${group.id}`, group.stories, FEW)}</Fold>
			{:else}
				{@render tiles("all", view.found, PAGE)}
				{#if !view.found.length}<EmptyState title={t("stories.noMatch")} />{/if}
			{/each}
		</section>
	</Page>
	<StoryDialogs bind:asking />
{:else if app.loaded}
	<EmptyState large title={t("home.start")}>
		{#snippet actions()}
			<Button look="primary" onclick={go({ page: "characters" })}><Icon name="characters" small />{t("home.pick")}</Button>
			<Button onclick={bring}><Icon name="download" small />{t("home.import")}</Button>
		{/snippet}
		{#if !app.providers.list.length}<Button look="text" onclick={go({ page: "settings", tab: "providers" })}><Icon name="providers" small />{t("home.connect")}</Button>{/if}
	</EmptyState>
{/if}
