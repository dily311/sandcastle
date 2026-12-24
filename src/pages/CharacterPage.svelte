<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import BarTools from "$/app/BarTools.svelte";
	import { assetsOf, cardText, fillNames, greetingsOf, introOf, isFavorite, tagsOf } from "$/app/people";
	import { partsOf, taglineOf } from "$/app/profile";
	import { useApp } from "$/app/state.svelte";
	import StoryTiles from "$/app/StoryTiles.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import AsideLayout from "$/ui/AsideLayout.svelte";
	import BottomBar from "$/ui/BottomBar.svelte";
	import Button from "$/ui/Button.svelte";
	import CardGrid from "$/ui/CardGrid.svelte";
	import GreetingPicker from "$/ui/GreetingPicker.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Page from "$/ui/Page.svelte";
	import PictureTile from "$/ui/PictureTile.svelte";
	import ProfileHeader from "$/ui/ProfileHeader.svelte";
	import Prose from "$/ui/Prose.svelte";
	import SectionHead from "$/ui/SectionHead.svelte";
	import ShowMore from "$/ui/ShowMore.svelte";
	import StatRow from "$/ui/StatRow.svelte";
	import TagList from "$/ui/TagList.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import { ago } from "$/ui/time";
	import Toc from "$/ui/Toc.svelte";
	import { viewer } from "$/ui/viewing.svelte";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** A character as someone to meet. What they are made of is on the editing page. */
	let { person }: { person: Person } = $props();
	const app = useApp();
	const PAGE = 60;
	const FEW = 5;
	let scroller = $state<HTMLElement>();
	let greeting = $state(0);
	let most = $state(FEW);
	let deleting = $state(false);
	let busy = $state(false);
	const assets = $derived(assetsOf(person));
	const fill = (text: string) => fillNames(text, person.name, app.persona?.name ?? "User");
	/** What the maker of the card says to people comes before what the card says to the model. */
	const about = $derived.by(() => {
		const said = partsOf(fill(introOf(person)));
		const card = [
			{ title: "", text: cardText(person, "description") },
			{ title: t("card.personality"), text: cardText(person, "personality") },
		];
		return (said.length ? said : card.filter(p => p.text.trim())).map((p, i) => ({ id: `about-${i}`, title: p.title || t("people.about"), text: fill(p.text) }));
	});
	const greetings = $derived(greetingsOf(person).map(fill));
	const stories = $derived(app.stories.filter(s => app.castOf(s.id).includes(person.id)));
	const pictures = $derived([
		...(assets.avatar ? [{ sha256: assets.avatar, name: person.name }] : []),
		...(assets.background ? [{ sha256: assets.background, name: t("pictures.background", { name: person.name }) }] : []),
		...assets.expressions.map(e => ({ sha256: e.blobSha256, name: e.label })),
	]);
	const cover = $derived(assets.background ?? assets.avatar);
	const facing = $derived(app.layout.narrow ? (assets.avatar ?? cover) : cover);
	const first = $derived(Math.min(...stories.map(s => Number(s.createdAtMs))));
	const day = (at: number) => new Date(at).toLocaleDateString(language(), new Date(at).getFullYear() === new Date().getFullYear() ? { month: "long", day: "numeric" } : { dateStyle: "medium" });
	const stats = $derived(
		stories.length
			? [
					{ label: t("stories.section"), value: stories.length.toLocaleString() },
					{ label: t("people.firstMet"), value: day(first) },
					{ label: t("people.lastMet"), value: ago(Number(stories[0].updatedAtMs), language()) },
				]
			: [],
	);
	const parts = $derived([
		...about.map(p => ({ id: p.id, label: p.title })),
		...(greetings.length ? [{ id: "greetings", label: t("card.greetings") }] : []),
		...[
			...(stories.length ? [{ id: "stories", label: t("stories.section"), count: stories.length }] : []),
			...(pictures.length ? [{ id: "gallery", label: t("people.gallery"), count: pictures.length }] : []),
			...(stats.length ? [{ id: "stats", label: t("people.stats") }] : []),
		].map((p, i) => ({ ...p, separated: i === 0 })),
	]);
	async function start() {
		busy = true;
		await app.startWith(person, greeting);
		busy = false;
	}
	const edit = () => app.router.go({ page: "characters", id: person.id, edit: true });
</script>

{#snippet heart()}<IconButton look="heart" icon="heart" label={t(isFavorite(person) ? "people.unfavorite" : "people.favorite")} aria-pressed={isFavorite(person)} onclick={() => app.favor(person.id, !isFavorite(person))} />{/snippet}
{#snippet go()}<Button look="primary" large={app.layout.narrow} disabled={busy} onclick={start}><Icon name="send" small />{t("people.start")}</Button>{/snippet}
{#if app.layout.narrow}
	<BarTools>
		{@render heart()}
		<Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true), ["start", "favorite"])} />
	</BarTools>
{/if}

<Page width="profile" bind:element={scroller}>
	<ProfileHeader name={person.name} intro={fill(taglineOf(person))} oncover={facing ? () => viewer.show(pictures, pictures.findIndex(p => p.sha256 === facing)) : undefined}>
		{#snippet cover()}<Thumb name={person.name} sha256={facing} shape="fill" large />{/snippet}
		{#snippet numbers()}<StatRow {stats} />{/snippet}
		{#snippet tools()}
			{#if !app.layout.narrow}
				{@render heart()}
				<IconButton icon="edit" label={t("people.edit")} onclick={edit} />
				<Menu icon="dots" label={t("stories.menu", { title: person.name })} items={personMenu(app, person, () => (deleting = true), ["start", "edit", "favorite"])} />
				{@render go()}
			{/if}
		{/snippet}
	</ProfileHeader>
	<AsideLayout size="toc" aside={app.layout.narrow ? undefined : aside}>
		{#each about as part, i (part.id)}
			<section id={part.id}>
				<SectionHead large title={part.title} />
				<Prose text={part.text}>{#if i === 0}<TagList label={t("people.tags")} tags={tagsOf(person)} />{/if}</Prose>
			</section>
		{:else}
			<section>
				<SectionHead large title={t("people.about")} />
				<Prose text={t("people.noAbout")} />
			</section>
		{/each}
		{#if greetings.length}
			<section id="greetings">
				<SectionHead large title={t("card.greetings")} />
				<Prose text={greetings[greeting]}>{#if greetings.length > 1}<GreetingPicker at={greeting} count={greetings.length} onstep={at => (greeting = at)} />{/if}</Prose>
			</section>
		{/if}
		{#if stories.length}
			<section id="stories">
				<SectionHead large title={t("stories.section")} count={stories.length} />
				<StoryTiles label={t("stories.section")} look="rows" stories={stories.slice(0, most)} />
				<ShowMore left={stories.length - most} onclick={() => (most += PAGE)} />
			</section>
		{/if}
		{#if pictures.length}
			<section id="gallery">
				<SectionHead large title={t("people.gallery")} count={pictures.length} />
				<CardGrid of="face" label={t("people.gallery")}>{#each pictures as one, i (i)}<PictureTile sha256={one.sha256} name={one.name} among={pictures} />{/each}</CardGrid>
			</section>
		{/if}
		{#if stats.length && !app.layout.narrow}
			<section id="stats">
				<SectionHead large title={t("people.stats")} />
				<StatRow {stats} />
			</section>
		{/if}
	</AsideLayout>
	{#if app.layout.narrow}<BottomBar>{@render go()}</BottomBar>{/if}
</Page>
{#snippet aside()}<Toc label={t("people.parts")} items={parts} {scroller} />{/snippet}

{#if deleting}<DeletePersonDialog {person} ondeleted={() => app.router.up({ page: "characters" })} onclose={() => (deleting = false)} />{/if}
