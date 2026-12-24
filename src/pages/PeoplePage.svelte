<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { cardText, isFavorite, tagsOf } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";
	import CharacterPage from "./CharacterPage.svelte";
	import PersonPage from "./PersonPage.svelte";

	/** One of the characters opens with `id`. */
	let { id, edit = false }: { id: string | undefined; edit?: boolean } = $props();
	const app = useApp();
	const page = "characters";
	const person = $derived(app.person(id ?? null));
	const all = $derived(app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)));
	let query = $state("");
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		return all.filter(p => `${p.name} ${tagsOf(p).join(" ")}`.toLocaleLowerCase().includes(words));
	});
	const menus: Record<string, ReturnType<typeof Menu> | undefined> = $state({});
	let deleting = $state.raw<Person | null>(null);
	const itemsOf = (p: Person): MenuItem[] => [
		{ label: t("people.start"), icon: "stories", run: () => void app.startWith(p) },
		{ label: t("people.edit"), icon: "edit", run: () => app.router.go({ page, id: p.id, edit: true }) },
		...personMenu(app, p, () => (deleting = p)),
	];
	let busy = $state(false);

	async function importCards() {
		busy = true;
		const created = await app.importCards();
		busy = false;
		if (created.length === 1) app.router.go({ page: "characters", id: created[0] });
	}
	async function create() {
		const created = await app.createPerson("character", t("people.newCharacter"));
		if (created) app.router.go({ page, id: created.id, edit: true });
	}
</script>

{#if person}
	{#key person.id}{#if edit}<PersonPage {person} />{:else}<CharacterPage {person} />{/if}{/key}
{:else}
	<div class="page">
		<div class="tools">
			<div class="search"><SearchField label={t("people.search")} bind:value={query} /></div>
			<Button disabled={busy} onclick={importCards}>{t(busy ? "people.importing" : "people.import")}</Button>
			<Button look="primary" onclick={create}><Icon name="plus" />{t("people.newCharacter")}</Button>
		</div>
		{#if shown.length}
			<ul>
				{#each shown as p (p.id)}
					<li oncontextmenu={e => menus[p.id]?.onContext(e, true)}>
						<div class="picture"><Thumb person={p} shape="fill" /></div>
						<div class="title">
							<h3>
								<!-- Covers the card, under the buttons. -->
								<a
									href={href({ page, id: p.id })}
									onclick={e => {
										e.preventDefault();
										app.router.go({ page, id: p.id });
									}}>{p.name}</a
								>
							</h3>
							<span>
								<IconButton icon="heart" label={t(isFavorite(p) ? "people.unfavoriteOf" : "people.favoriteOf", { name: p.name })} aria-pressed={isFavorite(p)} onclick={() => app.favor(p.id, !isFavorite(p))} />
								<Menu bind:this={menus[p.id]} icon="dots" label={t("stories.menu", { title: p.name })} items={itemsOf(p)} />
							</span>
						</div>
						<p>{cardText(p, "description")}</p>
					</li>
				{/each}
			</ul>
		{:else if app.loaded}
			<EmptyState title={t(all.length ? "common.noMatch" : "people.noCharacters")} body={all.length ? undefined : t("people.noCharactersBody")} />
		{/if}
	</div>
{/if}

{#if deleting}<DeletePersonDialog person={deleting} onclose={() => (deleting = null)} />{/if}

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-1) var(--space-5) var(--space-6);
	}
	.tools {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.search {
		display: flex;
		flex: 1 1 10rem;
		--field: var(--bg-field);
	}
	.tools > :global(button) {
		white-space: nowrap;
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 10rem), 1fr));
		gap: var(--space-4);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		min-width: 0;
	}
	a::after {
		position: absolute;
		inset: 0;
		border-radius: var(--radius-md);
		content: "";
	}
	a:focus-visible {
		outline: 0;
	}
	a:focus-visible::after {
		outline: 2px solid var(--focus-ring);
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.title span {
		position: relative;
		z-index: 1;
		display: flex;
		flex-shrink: 0;
	}
	.title span > :global(button:not([role])) {
		width: 2rem;
		height: 2rem;
	}
	.title :global([aria-pressed="true"]) {
		color: var(--red);
	}
	.picture {
		aspect-ratio: 3 / 4;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: 3rem;
	}
	li:hover .picture {
		opacity: 0.88;
	}
	h3 {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font-size: var(--fs-body);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	p {
		display: -webkit-box;
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	@media (max-width: 900px) {
		.page {
			gap: var(--space-4);
			padding: var(--space-1) var(--space-4) var(--space-4);
		}
		ul {
			grid-template-columns: repeat(auto-fill, minmax(min(100%, 8.5rem), 1fr));
			gap: var(--space-3);
		}
	}
	@media (max-width: 900px) {
		.search {
			flex-basis: 100%;
		}
		.tools > :global(button) {
			flex: 1;
		}
	}
</style>
