<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "../listing.svelte";
	import { useApp } from "../state.svelte";

	/** Adds characters to the contacts, several at once. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	let query = $state("");
	let picked = $state<string[]>([]);
	const others = $derived(app.people.filter(p => p.kind !== "persona" && !app.hostCastOf(p.id).length && !app.contactsOf(story.id).includes(p.id)).toSorted((a, b) => byName(a.name, b.name)));
	const found = $derived(others.filter(p => p.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
	async function submit(e: SubmitEvent) {
		e.preventDefault();
		onclose();
		await app.addContacts(story.id, picked);
	}
</script>

<Dialog title={t("contacts.add")} {onclose}>
	{#if others.length}
		<form onsubmit={submit}>
			<TextField label={t("contacts.find")} type="search" bind:value={query} />
			<fieldset aria-label={t("contacts.add")}>
				{#each found as person (person.id)}
					<label><input type="checkbox" value={person.id} bind:group={picked} /><Face {person} size="1.75rem" />{person.name}</label>
				{:else}<p>{t("contacts.notFound")}</p>{/each}
			</fieldset>
			<Button look="primary" type="submit" disabled={!picked.length}>{t("contacts.addMany", { count: String(picked.length) })}</Button>
		</form>
	{:else}
		<p>{t("contacts.everyone")}</p>
	{/if}
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	fieldset {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		max-height: 45vh;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		border: 0;
		font: var(--text-body);
	}
	label {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-button);
		cursor: pointer;
	}
	input {
		width: 1.125rem;
		height: 1.125rem;
		accent-color: var(--color-accent);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
