<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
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

<Dialog title={t("stories.deleteTitle")} {onclose}>
	<p>{t(app.settings?.deletePermanently ? "stories.deletePermanentBody" : "stories.deleteBody", { title: story.title })}</p>
	<div>
		<Button onclick={onclose}>{t("common.cancel")}</Button>
		<Button look="danger" disabled={busy} onclick={remove}>{t("stories.deleteConfirm")}</Button>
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
