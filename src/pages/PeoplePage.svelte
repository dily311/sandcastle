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
			<label>
				<Icon name="search" /><span class="sr-only">{t("people.search")}</span>
				<input type="search" placeholder={t("people.search")} bind:value={query} />
			</label>
			{#if page === "characters"}<Button disabled={busy} onclick={importCards}>{t(busy ? "people.importing" : "people.import")}</Button>{/if}
			<Button look="primary" onclick={create}><span class="plus"><Icon name="plus" /></span>{t(page === "characters" ? "people.newCharacter" : "people.newPersona")}</Button>
		</div>
		{#if shown.length}
			<ul>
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
						<p>{cardText(p, "description")}</p>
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
		gap: var(--space-5);
		padding: var(--space-1) var(--space-5) var(--space-6);
	}
	.tools {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	label {
		display: flex;
		flex: 1 1 10rem;
		align-items: center;
		gap: var(--space-2);
		height: 2.25rem;
		padding: 0 var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	label:focus-within {
		outline: 2px solid var(--focus-ring);
	}
	input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text-primary);
	}
	.tools > :global(button) {
		min-height: 2.25rem;
		white-space: nowrap;
	}
	.plus {
		display: inline-flex;
		color: var(--accent-icon);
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
		font-weight: var(--fw-heavy);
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
	.badge {
		padding: 0.125rem 0.375rem;
		border-radius: 0.25rem;
		background: var(--accent-soft);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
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
	@media (max-width: 560px) {
		label {
			flex-basis: 100%;
		}
		.tools > :global(button) {
			flex: 1;
		}
	}
</style>
