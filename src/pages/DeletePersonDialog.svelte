<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";

	let { person, ondeleted, onclose, commit }: { person: Person; ondeleted?: () => void; onclose: () => void; commit?: (id: string) => Promise<boolean> } = $props();
	const app = useApp();
	async function remove() {
		// Closing the parent can clear the reactive person prop immediately.
		const id = person.id;
		const save = commit ?? ((id: string) => app.removePerson(id));
		const done = ondeleted;
		onclose();
		if (await save(id)) done?.();
	}
</script>

<Dialog title={t("people.deleteTitle", { name: person.name })} {onclose}>
	<p>{t(app.settings?.deletePermanently ? "people.deletePermanentBody" : "people.deleteBody")}</p>
	<div>
		<Button onclick={onclose}>{t("common.cancel")}</Button>
		<Button look="danger" onclick={remove}>{t("stories.deleteConfirm")}</Button>
	</div>
</Dialog>

<style>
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
