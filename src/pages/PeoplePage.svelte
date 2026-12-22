<script lang="ts">
	import { cardText, tagsOf } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Portrait from "$/ui/Portrait.svelte";
	import PersonPage from "./PersonPage.svelte";

	/** Characters, or the person's own personas. One of them opens with `id`. */
	let { page, id }: { page: "characters" | "personas"; id: string | undefined } = $props();
	const app = useApp();
	const kind = $derived(page === "characters" ? "character" : "persona");
	const person = $derived(app.person(id ?? null));
	const all = $derived(app.people.filter(p => p.kind === kind).toSorted((a, b) => byName(a.name, b.name)));
	let query = $state("");
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		return all.filter(p => `${p.name} ${tagsOf(p).join(" ")}`.toLocaleLowerCase().includes(words));
	});
	let busy = $state(false);

	async function importCards() {
		busy = true;
		const created = await app.importCards();
		busy = false;
		if (created.length === 1) app.router.go({ page: "characters", id: created[0] });
	}
	async function create() {
		const created = await app.createPerson(kind, t(kind === "character" ? "people.newCharacter" : "people.newPersona"));
		if (created) app.router.go({ page, id: created.id });
	}
</script>

{#if person}
	{#key person.id}<PersonPage {person} />{/key}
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
					<li>
						<a
							href={href({ page, id: p.id })}
							onclick={e => {
								e.preventDefault();
								app.router.go({ page, id: p.id });
							}}
						>
							<div class="picture"><Portrait person={p} /></div>
							<h3>{p.name}</h3>
							{#if p.id === app.persona?.id && page === "personas"}<span class="badge">{t("providers.default")}</span>{/if}
							<p>{cardText(p, "description")}</p>
						</a>
					</li>
				{/each}
			</ul>
		{:else if app.loaded}
			<EmptyState title={t(all.length ? "common.noMatch" : page === "characters" ? "people.noCharacters" : "people.noPersonas")} body={all.length ? undefined : t(page === "characters" ? "people.noCharactersBody" : "people.noPersonasBody")} />
		{/if}
	</div>
{/if}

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
	a {
		display: block;
		height: 100%;
	}
	.picture {
		aspect-ratio: 3 / 4;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: 3rem;
	}
	a:hover .picture {
		opacity: 0.88;
	}
	h3 {
		margin-top: var(--space-2);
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
</style>
