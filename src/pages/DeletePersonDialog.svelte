<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";

	let { person, ondeleted, onclose }: { person: Person; ondeleted?: () => void; onclose: () => void } = $props();
	const app = useApp();
	async function remove() {
		// Closing may take the person away from here.
		const { id } = person;
		onclose();
		if (await app.removePerson(id)) ondeleted?.();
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
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
