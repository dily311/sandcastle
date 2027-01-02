<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import Badge from "$/ui/Badge.svelte";
	import { drop } from "$/app/drop";
	import { ACCEPT } from "$/app/imports.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { aliasesOf, cardText, isFavorite, tagsOf } from "$/app/people";
	import { byName } from "$/app/listing.svelte";
	import { href } from "$/app/router.svelte";
	import { createShape } from "$/app/shape.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import Page from "$/ui/Page.svelte";
	import PickBar from "$/ui/PickBar.svelte";
	import type { Setting } from "$/ui/OptionsPanel.svelte";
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
	// Collection-only feedback. Never remove or reinsert a cached record before the engine answers.
	let pending = $state.raw<{ ids: string[]; scope: string }[]>([]);
	const scope = $derived(`${kind}:${app.personaEpoch}:${app.visibilityEpoch}:${app.restoreGeneration}`);
	const pendingIds = $derived(new Set(pending.filter(op => op.scope === scope).flatMap(op => op.ids)));
	const all = $derived(app.people.filter(p => p.kind === kind).toSorted((a, b) => byName(a.name, b.name)));
	let query = $state("");
	const shape = createShape("people", "cards");
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		const found = all.filter(p => !pendingIds.has(p.id) && `${p.name} ${aliasesOf(p).join(" ")} ${tagsOf(p).join(" ")}`.toLocaleLowerCase().includes(words) && (only === "" || (only === LOVED ? isFavorite(p) : tagsOf(p).includes(only))));
		return sort === "name" ? found : found.toSorted((a, b) => lastMet(b) - lastMet(a));
	});
	const LOVED = "\0loved";
	/** Only the loved ones, or those with one tag. */
	let wanted = $state("");
	let sort = $state<"name" | "recent">("name");
	const tags = $derived([...new Set(all.flatMap(tagsOf))].toSorted(byName));
	const only = $derived(wanted === LOVED || tags.includes(wanted) ? wanted : "");
	const lastMet = (p: Person) => Math.max(0, ...app.stories.filter(s => s.personaId === p.id || app.castOf(s.id).includes(p.id)).map(s => Number(s.updatedAtMs)));
	const settings = $derived<Setting[]>([
		{ id: "only", icon: "filter", label: t("stories.filter"), choices: [{ value: "", label: t("stories.filter.all") }, { value: LOVED, label: t("people.favorite") }, ...tags.map(tag => ({ value: tag, label: tag }))].map(({ value, label }) => ({ label, checked: only === value, pick: () => (wanted = value) })) },
		{ id: "sort", icon: "sort", label: t("stories.sort"), choices: (["name", "recent"] as const).map(value => ({ label: t(`stories.groupSort.${value}`), checked: sort === value, pick: () => (sort = value) })) },
	]);
	const menus: Record<string, ReturnType<typeof Menu> | undefined> = $state({});
	let deleting = $state.raw<Person | null>(null);
	let picked = $state.raw<SvelteSet<string> | null>(null);
	$effect(() => {
		void kind;
		picked = null;
	});
	// A filtered-out person must never remain selected for deletion.
	$effect(() => {
		const visible = new Set(shown.map(p => p.id));
		for (const mark of picked ?? []) {
			if (!visible.has(mark)) picked?.delete(mark);
		}
	});
	async function removeFromList(ids: string[]) {
		if (!ids.length) return false;
		// Remote/unknown settings and irreversible deletion wait for confirmed success.
		if (app.transport.remote || app.settings?.deletePermanently !== false) return app.removePeople(ids);
		const op = { ids, scope };
		pending = [...pending, op];
		try {
			return await app.removePeople(ids);
		} finally {
			// On failure, removing only this overlay reveals the current authoritative list.
			pending = pending.filter(item => item !== op);
		}
	}
	async function removePicked() {
		const visible = new Set(shown.map(p => p.id));
		const gone = [...(picked ?? [])].filter(id => visible.has(id));
		picked = null;
		if (gone.length) await removeFromList(gone);
	}
	const itemsOf = (p: Person): MenuItem[] => [
		...(p.kind === "character" ? [{ label: t("people.start"), icon: "stories" as const, run: () => void app.startWith(p) }] : []),
		{ label: t("people.edit"), icon: "edit", run: () => app.router.go({ page, id: p.id, edit: p.kind === "character" }) },
		...personMenu(app, p, () => (deleting = p)),
	];
	const busy = $derived(app.imports.now !== null);

	async function importCards(given?: File[]) {
		const made = await app.imports.run(true, given);
		if (made?.people.length === 1 && !app.imports.report) app.router.go({ page: "characters", id: made.people[0] });
	}
	async function create() {
		const created = await app.createPerson(kind, t(kind === "character" ? "people.newCharacter" : "people.newPersona"));
		if (created) app.router.go({ page, id: created.id, edit: kind === "character" });
	}
</script>

{#if person}
	{#key person.id}{#if person.kind === "character" && !edit}<CharacterPage {person} />{:else}<PersonPage {person} />{/if}{/key}
{:else}
	<Page drop={page === "characters" && drop(ACCEPT, importCards, { over: "[data-region=main]" })}>
		<ListTools search={t(kind === "persona" ? "people.personaSearch" : "people.search")} bind:query {shape} {settings} changed={only !== ""} onpick={shown.length ? () => (picked = new SvelteSet()) : undefined} picking={picked ? picking : undefined} keepSearchWhilePicking>
			{#snippet end()}
				{#if page === "characters"}
					<Menu icon="plus" label={t("people.add")} items={[{ label: t("people.newCharacter"), icon: "plus", run: create }, { label: t(busy ? "people.importing" : "people.import"), icon: "download", disabled: busy, run: () => importCards() }]} />
				{:else}<IconButton icon="plus" label={t("people.newPersona")} onclick={create} />{/if}
			{/snippet}
		</ListTools>
		{#if pendingIds.size}<p class="pending" role="status">{t("people.trashing", { count: String(pendingIds.size) })}</p>{/if}
		{#if shown.length}
			<ul class="{shape.now.layout} {page}" style:--width-tile={shape.tile}>
				{#each shown as p (p.id)}
					<li class:picked={picked?.has(p.id)} oncontextmenu={e => !picked && menus[p.id]?.onContext(e, true)}>
						<div class="picture"><Portrait person={p} /></div>
						<div class="title">
							<h3>
								<!-- Covers the card, under the buttons. -->
								<a
									href={href({ page, id: p.id })}
									aria-pressed={picked ? picked.has(p.id) : undefined}
									role={picked ? "button" : undefined}
									onclick={e => {
										e.preventDefault();
										if (picked) return void (picked.has(p.id) ? picked.delete(p.id) : picked.add(p.id));
										app.router.go({ page, id: p.id });
									}}>{p.name}</a
								>{#if p.id === app.persona?.id && page === "personas"} <Badge tone="accent">{t("providers.default")}</Badge>{/if}
							</h3>
							{#if !picked}<span class:loved={isFavorite(p)}>
								<IconButton icon="heart" label={t(isFavorite(p) ? "people.unfavoriteOf" : "people.favoriteOf", { name: p.name })} aria-pressed={isFavorite(p)} onclick={() => app.favor(p.id, !isFavorite(p))} />
								<Menu bind:this={menus[p.id]} icon="dots" label={t("stories.menu", { title: p.name })} items={itemsOf(p)} />
							</span>{/if}
						</div>
						{#if shape.now.words}<p>{cardText(p, "description")}</p>{/if}
					</li>
				{/each}
			</ul>
		{:else if app.loaded && !pendingIds.size}
			<EmptyState icon={all.length ? "search" : page === "characters" ? "characters" : "person"} title={t(all.length ? "common.noMatch" : page === "characters" ? "people.noCharacters" : "people.noPersonas")} body={all.length ? undefined : t(page === "characters" ? "people.noCharactersBody" : "people.noPersonasBody")} />
		{/if}
	</Page>
{/if}

{#snippet picking()}
	{@const marks = picked!}
	<PickBar count={marks.size} all={shown.length > 0 && shown.every(p => marks.has(p.id))} body={t(app.settings?.deletePermanently ? "people.deletePermanentBody" : "people.deleteBody")} onall={() => (shown.every(p => marks.has(p.id)) ? marks.clear() : shown.forEach(p => marks.add(p.id)))} ondelete={removePicked} onclose={() => (picked = null)} />
{/snippet}

{#if deleting}<DeletePersonDialog person={deleting} commit={id => removeFromList([id])} onclose={() => (deleting = null)} />{/if}

<style>
	.pending {
		color: var(--color-text-soft);
		font: var(--text-caption);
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
		gap: 0;
		margin: 0 calc(-1 * var(--space-8));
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
	a::after {
		position: absolute;
		inset: 0;
		border-radius: var(--radius-card);
		content: "";
	}
	.picked a::after {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: var(--stroke-thick);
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
		margin-top: var(--space-8);
	}
	.title span {
		--height-control: var(--height-control-small);
		margin-right: calc(-1 * var(--bleed-icon-small));
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex-shrink: 0;
	}
	@media (hover: hover) {
		li:not(:hover) .title span:not(.loved):not(:focus-within) :global([aria-pressed]) {
			visibility: hidden;
		}
	}
	.title :global([aria-pressed="true"]) {
		background-color: transparent;
		color: var(--color-red-text);
	}
	.picture {
		aspect-ratio: var(--ratio-portrait);
		overflow: hidden;
		border-radius: var(--radius-card);
		background: var(--color-card);
		font: var(--text-page);
	}
	li:hover .picture {
		opacity: var(--opacity-hover);
	}
	h3 {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-6);
		min-width: 0;
		font: var(--text-body-medium);
	}
	h3 > a {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	p {
		display: -webkit-box;
		overflow: hidden;
		color: var(--color-text-faint);
		font: var(--text-caption);
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 1;
		line-clamp: 1;
	}
</style>
