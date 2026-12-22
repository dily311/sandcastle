<script lang="ts">
	import type { StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "../listing.svelte";
	import { isDaily } from "../people";
	import { useApp } from "../state.svelte";

	let { story, onmade, onclose }: { story: Story; onmade: (thread: Thread) => void; onclose: () => void } = $props();
	const app = useApp();
	const people = $derived(isDaily(story) ? app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)) : app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	let picked = $state<string[]>([]);
	let name = $state("");
	const suggested = $derived(people.filter(p => picked.includes(p.id)).map(p => p.name).join(", "));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (picked.length < 2 || !story.personaId) return;
		try {
			for (const id of picked) if (!app.castOf(story.id).includes(id)) await app.addCast(story.id, id);
			onmade(await app.commands.surfaceUpsertThreadV1({ storyId: story.id, channel: `group:${crypto.randomUUID()}`, surfaceKind: "group", title: name.trim() || suggested, participantIds: [story.personaId, ...picked], muted: false }));
			onclose();
		} catch (error) {
			showError(t("error.create"), error);
		}
	}
</script>

<Dialog title={t("phone.newGroup")} {onclose}>
	<form onsubmit={submit}>
		<TextField label={t("times.name")} placeholder={suggested} bind:value={name} />
		<fieldset>
			<legend>{t("phone.members")}</legend>
			{#each people as person (person.id)}
				<label><input type="checkbox" value={person.id} bind:group={picked} /><Face {person} size="1.75rem" />{person.name}</label>
			{/each}
		</fieldset>
		<Button look="primary" type="submit" disabled={picked.length < 2}>{t("phone.makeGroup")}</Button>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	fieldset {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		max-height: 40vh;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		border: 0;
		font-size: var(--fs-secondary);
	}
	legend {
		color: var(--text-secondary);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 2.5rem;
		cursor: pointer;
	}
	input {
		width: 1.125rem;
		height: 1.125rem;
		accent-color: var(--accent);
	}
</style>
