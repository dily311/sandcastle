<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { cardText, isFavorite, tagsOf } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href } from "$/app/router.svelte";
	import { createShape } from "$/app/shape.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import DeletePersonDialog from "./DeletePersonDialog.svelte";
	import { personMenu } from "./personMenu.svelte";
	import CharacterPage from "./CharacterPage.svelte";
	import PersonPage from "./PersonPage.svelte";

	/** Characters, or the person's own personas. One of them opens with `id`. */
	let { page, id, edit = false }: { page: "characters" | "personas"; id: string | undefined; edit?: boolean } = $props();
	const app = useApp();
	const kind = $derived(page === "characters" ? "character" : "persona");
	const person = $derived(app.person(id ?? null));
	const all = $derived(app.people.filter(p => p.kind === kind).toSorted((a, b) => byName(a.name, b.name)));
	let query = $state("");
	const shape = createShape("people", "cards");
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		return all.filter(p => `${p.name} ${tagsOf(p).join(" ")}`.toLocaleLowerCase().includes(words));
	});
	const menus: Record<string, ReturnType<typeof Menu> | undefined> = $state({});
	let deleting = $state.raw<Person | null>(null);
	const itemsOf = (p: Person): MenuItem[] => [
		...(p.kind === "character" ? [{ label: t("people.start"), icon: "stories" as const, run: () => void app.startWith(p) }] : []),
		{ label: t("people.edit"), icon: "edit", run: () => app.router.go({ page, id: p.id, edit: p.kind === "character" }) },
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
		const created = await app.createPerson(kind, t(kind === "character" ? "people.newCharacter" : "people.newPersona"));
		if (created) app.router.go({ page, id: created.id, edit: kind === "character" });
	}
</script>

{#if person}
	{#key person.id}{#if edit || person.kind !== "character"}<PersonPage {person} />{:else}<CharacterPage {person} />{/if}{/key}
{:else}
	<div class="page">
		<div class="tools">
			<SearchField label={t("people.search")} bind:value={query} />
			<Menu icon={shape.now.layout === "cards" ? "grid" : "list"} label={t("shape.label")} items={shape.items()} />
			{#if page === "characters"}<Button disabled={busy} onclick={importCards}>{t(busy ? "people.importing" : "people.import")}</Button>{/if}
			<Button look="primary" onclick={create}><Icon name="plus" />{t(page === "characters" ? "people.newCharacter" : "people.newPersona")}</Button>
		</div>
		{#if shown.length}
			<ul class={shape.now.layout} style:--width-tile={shape.tile}>
				{#each shown as p (p.id)}
					<li oncontextmenu={e => menus[p.id]?.onContext(e, true)}>
						<div class="picture"><Portrait person={p} /></div>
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
						{#if p.id === app.persona?.id && page === "personas"}<small class="badge">{t("providers.default")}</small>{/if}
						{#if shape.now.words}<p>{cardText(p, "description")}</p>{/if}
					</li>
				{/each}
			</ul>
		{:else if app.loaded}
			<EmptyState title={t(all.length ? "common.noMatch" : page === "characters" ? "people.noCharacters" : "people.noPersonas")} body={all.length ? undefined : t(page === "characters" ? "people.noCharactersBody" : "people.noPersonasBody")} />
		{/if}
	</div>
{/if}

{#if deleting}<DeletePersonDialog person={deleting} onclose={() => (deleting = null)} />{/if}

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-20);
		width: 100%;
		max-width: calc(var(--width-page) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-12) var(--space-page) var(--space-64);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.tools > :global(button) {
		min-height: var(--height-control);
		white-space: nowrap;
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--width-tile)), 1fr));
		gap: var(--space-24) var(--space-16);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		position: relative;
		min-width: 0;
	}
	.list {
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-4);
	}
	.list li {
		display: grid;
		grid-template-columns: var(--size-avatar-header) minmax(0, 1fr) auto;
		align-items: center;
		gap: 0 var(--space-12);
		min-height: var(--height-item);
		padding: var(--space-6) var(--space-8);
		border-radius: var(--radius-control);
	}
	.list li:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.list .picture {
		grid-row: 1 / 3;
		aspect-ratio: 1;
		border-radius: var(--radius-round);
		font: var(--text-body-strong);
	}
	.list .title {
		grid-column: 2 / 4;
		margin-top: 0;
	}
	.list p {
		grid-column: 2 / 4;
		-webkit-line-clamp: 1;
		line-clamp: 1;
	}
	.list .badge {
		grid-row: 1;
		grid-column: 3;
		margin-right: 4.5rem;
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
		outline: var(--stroke-thick) solid var(--color-focus);
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		margin-top: var(--space-4);
	}
	.title span {
		--height-control: var(--height-control-small);
		margin-right: calc(-1 * var(--bleed-icon-small));
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex-shrink: 0;
	}
	.title :global([aria-pressed="true"]) {
		color: var(--color-red-text);
	}
	.picture {
		aspect-ratio: var(--ratio-portrait);
		overflow: hidden;
		border-radius: var(--radius-card);
		background: var(--color-card);
		font: var(--text-title);
	}
	li:hover .picture {
		opacity: var(--opacity-hover);
	}
	h3 {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	p {
		display: -webkit-box;
		overflow: hidden;
		color: var(--color-text-soft);
		font: var(--text-body);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
	}
	.badge {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-small);
		background: var(--color-accent-soft);
		font: var(--text-caption-medium);
	}
	@media (max-width: 900px) {
		.page {
			gap: var(--space-16);
			padding: var(--space-4) var(--space-16) var(--space-16);
		}
		ul {
			grid-template-columns: repeat(auto-fill, minmax(min(100%, 8.5rem), 1fr));
			gap: var(--space-12);
		}
	}
</style>
