<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import ConfirmDialog from "$/ui/ConfirmDialog.svelte";

	let { person, ondeleted, onclose }: { person: Person; ondeleted?: () => void; onclose: () => void } = $props();
	const app = useApp();
	async function remove() {
		// Closing may take the person away from here.
		const { id } = person;
		onclose();
		if (await app.removePerson(id)) ondeleted?.();
	}
</script>

<ConfirmDialog title={t("people.deleteTitle", { name: person.name })} body={t(app.settings?.deletePermanently ? "people.deletePermanentBody" : "people.deleteBody")} action={t("stories.deleteConfirm")} onconfirm={remove} {onclose} />
