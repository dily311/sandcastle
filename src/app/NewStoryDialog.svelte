<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "./listing.svelte";
	import { fillNames, greetingsOf } from "./people";
	import { useApp } from "./state.svelte";

	let { onclose }: { onclose: () => void } = $props();
	const app = useApp();
	/** Longer lists get a search field. */
	const MANY = 8;
	const personas = $derived(app.people.filter(p => p.kind === "persona"));
	const characters = $derived(app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)));
	const cast = new SvelteSet<string>();
	let title = $state("");
	let persona = $state(untrack(() => app.persona?.id ?? ""));
	let query = $state("");
	let greeting = $state("0");
	let writesFirst = $state(false);
	let busy = $state(false);

	const chosen = $derived([...cast].flatMap(id => app.person(id) ?? []));
	// The first character with something to say opens the story.
	const opener = $derived(chosen.find(p => greetingsOf(p).length));
	const greetings = $derived(opener ? greetingsOf(opener).map(text => fillNames(text, opener.name, app.person(persona)?.name ?? "User")) : []);
	const opening = $derived(greetings[Number(greeting)]);
	const suggested = $derived(chosen.map(p => p.name).join(", ") || t("stories.new"));
	const listed = $derived(characters.filter(p => p.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));

	$effect(() => {
		void opener?.id;
		greeting = "0";
	});
	/** A card with people of its own brings them along, and is a story by itself. */
	function pick(id: string, on: boolean) {
		const isHost = (one: string) => app.hostCastOf(one).length > 0;
		if (!on) return cast.delete(id);
		if (isHost(id) || [...cast].some(isHost)) cast.clear();
		cast.add(id);
	}
	async function create(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		busy = true;
		const others = greetings.filter((_, i) => String(i) !== greeting);
		const done = await app.create({
			title: title.trim() || suggested,
			personaId: persona || null,
			cast: [...cast],
			greeting: opener && opening ? { characterId: opener.id, body: opening, others } : null,
			writesFirst: writesFirst && !!persona && cast.size > 0,
		});
		busy = false;
		if (done) onclose();
	}
</script>

<Dialog title={t("stories.new")} {onclose}>
	<form onsubmit={create}>
		<TextField label={t("stories.title")} placeholder={suggested} maxlength={200} bind:value={title} />
		<div class="field">
			<span aria-hidden="true">{t("story.persona")}</span>
			<Select
				label={t("story.persona")}
				value={persona}
				options={[...personas.map(p => ({ value: p.id, label: p.name })), { value: "", label: t("story.nobody") }]}
				onchange={id => (persona = id)}
			/>
		</div>
		<fieldset>
			<legend>{t("story.cast")}</legend>
			{#if characters.length > MANY}<TextField bare label={t("people.search")} type="search" placeholder={t("people.search")} bind:value={query} />{/if}
			<div class="cast">
				{#each listed as p (p.id)}
					<label class:on={cast.has(p.id)}>
						<input class="sr-only" type="checkbox" checked={cast.has(p.id)} onchange={e => pick(p.id, e.currentTarget.checked)} />
						<Face person={p} size="1.5rem" />{p.name}
					</label>
				{:else}
					<p>{t(characters.length ? "common.noMatch" : "people.noCharactersBody")}</p>
				{/each}
			</div>
		</fieldset>
		{#if opener}
			<div class="field">
				<span aria-hidden="true">{t("story.opening")}</span>
				<Select
					label={t("story.opening")}
					value={greeting}
					options={[...greetings.map((_, i) => ({ value: String(i), label: t("card.greeting", { n: String(i + 1) }) })), { value: "none", label: t("story.noOpening") }]}
					onchange={value => (greeting = value)}
				/>
				{#if opening}<p class="opening">{opening}</p>{/if}
			</div>
		{/if}
		{#if persona && cast.size}
			<div class="switch"><div><b>{t("life.firstNew")}</b><p>{t("life.firstHelp")}</p></div><Switch label={t("life.firstNew")} checked={writesFirst} onchange={on => (writesFirst = on)} /></div>
		{/if}
		<div class="actions">
			<Button onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={busy}>{t("stories.create")}</Button>
		</div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.field > span,
	legend {
		padding: 0;
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.field :global(select) {
		width: 100%;
		height: var(--height-button);
		background: var(--color-input);
	}
	.switch {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-16);
	}
	.switch b {
		font: var(--text-body-medium);
	}
	fieldset {
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		margin-bottom: var(--space-4);
	}
	.cast {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
		max-height: 11rem;
		margin-top: var(--space-4);
		overflow-y: auto;
	}
	label {
		position: relative;
		display: inline-flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-property);
		padding: 0 var(--space-12) 0 var(--space-6);
		border-radius: var(--radius-control);
		background: var(--color-input);
		font: var(--text-body);
		cursor: pointer;
	}
	label:hover {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.on {
		background: var(--color-accent-soft);
		font-weight: var(--weight-strong);
	}
	label:has(:focus-visible) {
		outline: var(--stroke-thick) solid var(--color-focus);
		outline-offset: -2px;
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.opening {
		max-height: 7.5rem;
		padding: var(--space-8) var(--space-12);
		overflow-y: auto;
		border-radius: var(--radius-control);
		background: var(--color-input);
		white-space: pre-wrap;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
