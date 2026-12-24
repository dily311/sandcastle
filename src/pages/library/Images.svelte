<script lang="ts">
	import type { Snippet } from "svelte";
	import type { BlobRecordV1 as Kept } from "$/lib/bindings";
	import FilterChips from "$/ui/FilterChips.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import { showError } from "$/ui/notices.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import { nameOf, usesOf } from "$/app/pictureUses";
	import Picture from "$/ui/Picture.svelte";

	/** Every picture kept in the app, and who uses it. `children` stand between the search and the pictures. */
	let { children }: { children: Snippet } = $props();
	const app = useApp();
	const PAGE = 60;
	const wheres = ["all", "people", "items", "stories", "rest"] as const;
	type Where = (typeof wheres)[number];
	let kept = $state.raw<Kept[] | null>(null);
	let where = $state<Where>("all");
	let most = $state(PAGE);

	$effect(() => {
		Promise.all([app.commands.blobListImagesV1(), app.library.load()]).then(
			([found]) => (kept = found),
			error => showError(t("error.load"), error),
		);
	});
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const uses = $derived(usesOf(app));
	const nameIn = (k: Kept) => nameOf(uses, k);
	const matching = $derived((kept ?? []).filter(k => (where === "all" || (where === "rest" ? !uses.has(k.sha256) : uses.get(k.sha256)?.some(u => u.where === where))) && nameIn(k).toLocaleLowerCase().includes(words)));
	const shown = $derived(matching.map(k => ({ sha256: k.sha256, name: nameIn(k) })));
</script>

<SearchField label={t("library.searchImages")} bind:value={query} />
{@render children()}
<FilterChips label={t("pictures.show")} value={where} options={wheres.map(value => ({ value, label: t(`library.imageOf.${value}`) }))} onchange={value => ((where = value), (most = PAGE))} />
{#if matching.length}
	<ul aria-label={t("library.image")}>
		{#each shown.slice(0, most) as one (one.sha256)}
			<li><Picture sha256={one.sha256} small among={shown} /><span>{one.name}</span></li>
		{/each}
	</ul>
	{#if matching.length > most}<div><Button onclick={() => (most += PAGE)}>{t("library.moreImages")}</Button></div>{/if}
{:else if kept}
	<EmptyState title={t(kept.length ? "common.noMatch" : "library.noImages")} />
{/if}

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr));
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	li > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li > :global(button) {
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		aspect-ratio: 1;
	}
	li > :global(button img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
