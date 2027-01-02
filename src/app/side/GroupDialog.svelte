<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "../listing.svelte";
	import { isDaily, othersIn, withRoom } from "../people";
	import { useApp } from "../state.svelte";

	/** A new group, or who is in the one given. From a room of two the other one comes along. */
	let { story, from, onmade, onclose }: { story: Story; from?: Thread; onmade: (thread: Thread) => void; onclose: () => void } = $props();
	const app = useApp();
	const people = $derived.by(() => {
		const known = [...new Set([...app.contactsOf(story.id), ...(from ? othersIn(story, from) : [])])].flatMap(id => app.person(id) ?? []);
		return isDaily(story) ? known.toSorted((a, b) => byName(a.name, b.name)) : known;
	});
	const group = $derived(from?.surfaceKind === "group" ? from : undefined);
	let picked = $state<string[]>(untrack(() => (from ? othersIn(story, from) : [])));
	let name = $state(untrack(() => (from?.surfaceKind === "group" ? from.title : "")));
	const FEWEST = $derived(group ? 1 : 2);
	const suggested = $derived(people.filter(p => picked.includes(p.id)).map(p => p.name).join(", "));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (picked.length < FEWEST || !story.personaId) return;
		try {
			if (group) {
				const members = [...new Set([...group.participantIds, ...picked])];
				const left = members.filter(id => id !== story.personaId && !picked.includes(id));
				await app.commands.surfaceUpsertThreadV1({ id: group.id, storyId: story.id, channel: group.channel, surfaceKind: "group", title: name.trim() || suggested, participantIds: members, muted: group.muted, ...app.sealed() });
				await app.patchStoryMeta(story.id, withRoom(story, group.channel, { left: left.length ? left : undefined }));
				onmade(group);
				return onclose();
			}
			onmade(await app.commands.surfaceUpsertThreadV1({ storyId: story.id, channel: `group:${crypto.randomUUID()}`, surfaceKind: "group", title: name.trim() || suggested, participantIds: [story.personaId, ...picked], muted: false, ...app.sealed() }));
			onclose();
		} catch (error) {
			showError(t("error.create"), error);
		}
	}
</script>

<Dialog title={t(from ? "room.members" : "phone.newGroup")} {onclose}>
	<form onsubmit={submit}>
		<TextField label={t("times.name")} placeholder={suggested} bind:value={name} />
		<fieldset>
			<legend>{t(group ? "room.who" : "phone.members")}</legend>
			{#each people as person (person.id)}
				<label><input type="checkbox" value={person.id} bind:group={picked} /><Face {person} size="1.75rem" />{person.name}</label>
			{/each}
		</fieldset>
		<Button look="primary" type="submit" disabled={picked.length < FEWEST}>{t(group ? "common.save" : "phone.makeGroup")}</Button>
	</form>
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
		max-height: 40vh;
		margin: 0;
		padding: 0;
		overflow-y: auto;
		border: 0;
		font: var(--text-body);
	}
	legend {
		color: var(--color-text-soft);
	}
	label {
		display: flex;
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
</style>
