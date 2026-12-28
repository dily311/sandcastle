<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";

	/** Draws the scene that ends with an entry. What will be drawn can be changed first. */
	let { story, event, onclose }: { story: Story; event: StoryEvent; onclose: () => void } = $props();
	const { commands, touch, fence } = useApp();
	let prompt = $state("");
	let busy = $state<"writing" | "drawing" | null>(null);

	async function describe() {
		busy = "writing";
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = fence();
			prompt = await commands.imagePromptV1(story.id, event.seq, expectedVisibilityEpoch, expectedRestoreGeneration);
		} catch (error) {
			showError(t("error.draw"), error);
		}
		busy = null;
	}
	async function draw(e: SubmitEvent) {
		e.preventDefault();
		if (!prompt.trim() || busy) return;
		busy = "drawing";
		try {
			await commands.imageGenerateV1({ prompt: prompt.trim(), storyId: story.id, afterSeq: event.seq, ...fence() });
			touch();
			onclose();
		} catch (error) {
			showError(t("error.draw"), error);
		}
		busy = null;
	}
</script>

<Dialog title={t("entry.draw")} {onclose}>
	<form onsubmit={draw}>
		<TextField label={t("draw.prompt")} rows={6} placeholder={t("draw.placeholder")} bind:value={prompt} />
		<p>{t("draw.help")}</p>
		<div><Button disabled={busy !== null} onclick={describe}>{t(busy === "writing" ? "draw.writing" : "draw.describe")}</Button><Button look="primary" type="submit" disabled={!prompt.trim() || busy !== null}>{t(busy === "drawing" ? "draw.drawing" : "draw.draw")}</Button></div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
