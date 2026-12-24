<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story, StoryThreadV1 as Thread } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { byName } from "../listing.svelte";
	import { isDaily, othersIn, withRoom } from "../people";
	import { useApp } from "../state.svelte";

	/** A new group, or who is in the one given. From a room of two the other one comes along. */
	let { story, from, onmade, onclose }: { story: Story; from?: Thread; onmade: (thread: Thread) => void; onclose: () => void } = $props();
	const app = useApp();
	const people = $derived(isDaily(story) ? app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)) : app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const group = $derived(from?.surfaceKind === "group" ? from : undefined);
	let picked = $state<string[]>(untrack(() => (from ? othersIn(story, from) : [])));
	let name = $state(untrack(() => (from?.surfaceKind === "group" ? from.title : "")));
	const FEWEST = $derived(group ? 1 : 2);
	const suggested = $derived(people.filter(p => picked.includes(p.id)).map(p => p.name).join(", "));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (picked.length < FEWEST || !story.personaId) return;
		try {
			for (const id of picked) if (!app.castOf(story.id).includes(id)) await app.addCast(story.id, id);
			if (group) {
				const members = [...new Set([...group.participantIds, ...picked])];
				const left = members.filter(id => id !== story.personaId && !picked.includes(id));
				await app.commands.surfaceUpsertThreadV1({ id: group.id, storyId: story.id, channel: group.channel, surfaceKind: "group", title: name.trim() || suggested, participantIds: members, muted: group.muted });
				await app.patchStoryMeta(story.id, withRoom(story, group.channel, { left: left.length ? left : undefined }));
				onmade(group);
				return onclose();
			}
			onmade(await app.commands.surfaceUpsertThreadV1({ storyId: story.id, channel: `group:${crypto.randomUUID()}`, surfaceKind: "group", title: name.trim() || suggested, participantIds: [story.personaId, ...picked], muted: false }));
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
				<label><input type="checkbox" value={person.id} bind:group={picked} /><Thumb {person} size="1.75rem" />{person.name}</label>
			{/each}
		</fieldset>
		<Button look="primary" type="submit" disabled={picked.length < FEWEST}>{t(group ? "common.save" : "phone.makeGroup")}</Button>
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
