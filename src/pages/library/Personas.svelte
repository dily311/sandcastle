<script lang="ts">
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { byName } from "$/app/listing.svelte";
	import { cardText, introOf } from "$/app/people";
	import PersonaEditor from "$/app/PersonaEditor.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import DeletePersonDialog from "../DeletePersonDialog.svelte";

	/** Everyone the person can be. `children` stand between the search and the list. */
	let { children }: { children: Snippet } = $props();
	const app = useApp();
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const all = $derived(app.people.filter(p => p.kind === "persona").toSorted((a, b) => byName(a.name, b.name)));
	const shown = $derived(all.filter(p => `${p.name} ${introOf(p)}`.toLocaleLowerCase().includes(words)));
	let editing = $state.raw<Person | "new" | null>(null);
	let deleting = $state.raw<Person | null>(null);
	const menu = (p: Person): MenuItem[] => [
		{ label: t("people.edit"), icon: "edit", run: () => (editing = p) },
		{ label: t("providers.makeDefault"), icon: "check", disabled: app.persona?.id === p.id, run: () => void app.change({ defaultPersonaId: p.id }) },
		{ label: t("stories.delete"), icon: "trash", danger: true, separated: true, run: () => (deleting = p) },
	];
</script>

<div class="tools">
	<div class="search"><SearchField label={t("common.search")} bind:value={query} /></div>
	<Button look="primary" onclick={() => (editing = "new")}><Icon name="plus" small />{t("people.newPersona")}</Button>
</div>
{@render children()}
{#if shown.length}
	<ul aria-label={t("story.persona")}>
		{#each shown as p (p.id)}
			{@const words = introOf(p) || cardText(p, "description")}
			<li>
				<button type="button" onclick={() => (editing = p)}>
					<Thumb person={p} size="2.25rem" />
					<span><b>{p.name}</b>{#if words}<small>{words}</small>{/if}</span>
					{#if app.persona?.id === p.id}<em>{t("providers.default")}</em>{/if}
				</button>
				<Menu label={t("stories.menu", { title: p.name })} items={menu(p)} />
			</li>
		{/each}
	</ul>
{:else if app.loaded}
	<EmptyState title={t(all.length ? "common.noMatch" : "people.noPersonas")} body={all.length ? undefined : t("people.noPersonasBody")} />
{/if}

{#if editing}<PersonaEditor person={editing === "new" ? undefined : editing} onclose={() => (editing = null)} />{/if}
{#if deleting}<DeletePersonDialog person={deleting} onclose={() => (deleting = null)} />{/if}

<style>
	.tools {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.search {
		display: flex;
		flex: 1 1 12rem;
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding-right: var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	li > button {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-3);
		min-width: 0;
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		text-align: left;
	}
	li > button:hover {
		background: var(--bg-hover);
	}
	li > button > span:last-of-type {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	b,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small,
	em {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-style: normal;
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
