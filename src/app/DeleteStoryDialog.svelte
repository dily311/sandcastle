<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import ConfirmDialog from "$/ui/ConfirmDialog.svelte";
	import { useApp } from "./state.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	let busy = $state(false);

	async function remove() {
		busy = true;
		if (await app.remove(story.id)) onclose();
		busy = false;
	}
</script>

<ConfirmDialog title={t("stories.deleteTitle")} body={t(app.settings?.deletePermanently ? "stories.deletePermanentBody" : "stories.deleteBody", { title: story.title })} action={t("stories.deleteConfirm")} {busy} onconfirm={remove} {onclose} />
