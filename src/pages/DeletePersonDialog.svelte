<script lang="ts">
	import type { PersonRecordV1_Serialize as Person, SoloStoryTrashPreviewV1 } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";

	let { person, ondeleted, onclose, commit }: { person: Person; ondeleted?: () => void; onclose: () => void; commit?: (id: string) => Promise<boolean> } = $props();
	const app = useApp();
	const available = $derived(person.kind === "character" && !app.transport.remote && app.settings?.deletePermanently === false);
	let preview = $state.raw<SoloStoryTrashPreviewV1 | null>(null);
	let includeSolo = $state(false);
	let busy = $state(false);
	let loading = $state(false);
	let failed = $state(false);
	let sequence = $state(0);
	$effect(() => {
		void sequence;
		const id = person.id;
		void app.personaEpoch;
		preview = null;
		includeSolo = false;
		failed = false;
		loading = available;
		if (!available) return;
		let active = true;
		void app.commands.storyPreviewSoloTrashV1(id).then(result => {
			if (active) preview = result;
		}, () => {
			if (active) failed = true;
		}).finally(() => {
			if (active) loading = false;
		});
		return () => { active = false; };
	});
	async function remove() {
		// Closing the parent can clear the reactive person prop immediately.
		const id = person.id;
		const save = commit ?? ((id: string) => app.removePerson(id));
		const done = ondeleted;
		const close = onclose;
		const chosen = available && includeSolo ? preview : null;
		if (chosen) {
			busy = true;
			const removed = await app.trashPersonWithSoloStories(id, chosen);
			busy = false;
			if (removed) {
				close();
				done?.();
			} else {
				// A changed preview never silently deletes the character alone.
				sequence++;
			}
			return;
		}
		close();
		if (await save(id)) done?.();
	}
</script>

<Dialog title={t("people.deleteTitle", { name: person.name })} onclose={() => { if (!busy) onclose(); }}>
	<p>{t(app.settings?.deletePermanently ? "people.deletePermanentBody" : "people.deleteBody")}</p>
	{#if person.kind === "character" && !app.transport.remote}
		{#if app.settings?.deletePermanently}
			<p>{t("people.soloTrashPermanent")}</p>
		{:else if loading}
			<p role="status">{t("people.soloTrashLoading")}</p>
		{:else if failed}
			<p>{t("people.soloTrashUnavailable")}</p>
		{:else if preview?.storyIds.length}
			<label><input type="checkbox" bind:checked={includeSolo} disabled={busy} />{t("people.soloTrashChoice", { count: String(preview.storyIds.length) })}</label>
			<p>{t("people.soloTrashHelp")}</p>
		{/if}
	{/if}
	<div>
		<Button onclick={onclose} disabled={busy}>{t("common.cancel")}</Button>
		<Button look="danger" onclick={remove} disabled={busy}>{t("stories.deleteConfirm")}</Button>
	</div>
</Dialog>

<style>
	label {
		display: flex;
		align-items: flex-start;
		gap: var(--space-8);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
