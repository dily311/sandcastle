<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { useApp } from "./state.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	let title = $state(untrack(() => story.title));
	let busy = $state(false);

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (busy || !title.trim()) return;
		busy = true;
		if (await app.rename(story.id, title.trim())) onclose();
		busy = false;
	}
</script>

<Dialog title={t("stories.rename")} {onclose}>
	<form onsubmit={save}>
		<label>{t("stories.title")}<input type="text" maxlength="200" bind:value={title} /></label>
		<div class="actions">
			<Button onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={busy || !title.trim()}>{t("common.save")}</Button>
		</div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	input {
		min-height: 2.5rem;
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-primary);
		font-size: var(--fs-body);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
