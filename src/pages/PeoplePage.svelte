<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { isFavorite } from "$/app/people";
	import { createPeopleView, peopleKinds } from "$/app/peopleView.svelte";
	import { taglineOf } from "$/app/profile";
	import { href, type Route } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import CardGrid from "$/ui/CardGrid.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import FilterChips from "$/ui/FilterChips.svelte";
	import FilterMenu from "$/ui/FilterMenu.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import MediaCard from "$/ui/MediaCard.svelte";
	import Menu from "$/ui/Menu.svelte";
	import Page from "$/ui/Page.svelte";
	import ShowMore from "$/ui/ShowMore.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Toolbar from "$/ui/Toolbar.svelte";
	import CharacterEditPage from "./CharacterEditPage.svelte";
	import CharacterPage from "./CharacterPage.svelte";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";

	/** One of the characters opens with `id`. */
	let { id, edit = false }: { id: string | undefined; edit?: boolean } = $props();
	const app = useApp();
	const PAGE = 60;
	const person = $derived(app.person(id ?? null));
	let query = $state("");
	let most = $state(PAGE);
	const view = createPeopleView(app, () => query);
	let deleting = $state.raw<Person | null>(null);
	let busy = $state(false);

	async function bring() {
		busy = true;
		const created = await app.importCards();
		busy = false;
		if (created.length === 1) app.router.go({ page: "characters", id: created[0] });
	}
	async function create() {
		const created = await app.createPerson("character", t("people.newCharacter"));
		if (created) app.router.go({ page: "characters", id: created.id, edit: true });
	}
	const link = (route: Route) => ({
		href: href(route),
		onclick: (e: MouseEvent) => {
			if (e.ctrlKey || e.metaKey || e.shiftKey) return;
			e.preventDefault();
			app.router.go(route);
		},
	});
</script>

{#if person}
	{#key person.id}{#if edit}<CharacterEditPage {person} />{:else}<CharacterPage {person} />{/if}{/key}
{:else}
	<Page>
		<Toolbar label={t("people.search")} bind:query>
			{#snippet chips()}<FilterChips label={t("stories.filter")} value={view.kind} options={peopleKinds.map(value => ({ value, label: t(`people.kind.${value}`) }))} onchange={kind => (view.kind = kind)} />{/snippet}
			<FilterMenu label={t("stories.filter")} settings={view.settings} onreset={view.onreset} />
			<Menu
				look="add"
				icon="plus"
				label={t("people.add")}
				items={[
					{ label: t("people.newCharacter"), icon: "characters", run: create },
					{ label: t(busy ? "people.importing" : "people.import"), icon: "download", disabled: busy, run: bring },
				]}
			/>
		</Toolbar>
		{#if view.found.length}
			<CardGrid of="person" label={t("nav.characters")}>
				{#each view.found.slice(0, most) as p (p.id)}
					<MediaCard title={p.name} detail={taglineOf(p)} menu={{ label: t("stories.menu", { title: p.name }), items: personMenu(app, p, () => (deleting = p)) }} corner={isFavorite(p) ? corner : undefined} {...link({ page: "characters", id: p.id })}>
						{#snippet picture()}<Thumb person={p} shape="portrait" />{/snippet}
					</MediaCard>
					{#snippet corner()}<IconButton look="heart" icon="heart" label={t("people.unfavoriteOf", { name: p.name })} aria-pressed onclick={() => app.favor(p.id, false)} />{/snippet}
				{/each}
			</CardGrid>
			<ShowMore left={view.found.length - most} onclick={() => (most += PAGE)} />
		{:else if view.all.length}
			<EmptyState title={t("common.noMatch")} />
		{:else if app.loaded}
			<EmptyState large title={t("people.noCharacters")} body={t("people.noCharactersBody")}>
				{#snippet actions()}
					<Button look="primary" onclick={create}><Icon name="plus" small />{t("people.newCharacter")}</Button>
					<Button disabled={busy} onclick={bring}><Icon name="download" small />{t("people.import")}</Button>
				{/snippet}
			</EmptyState>
		{/if}
	</Page>
{/if}

{#if deleting}<DeletePersonDialog person={deleting} onclose={() => (deleting = null)} />{/if}
