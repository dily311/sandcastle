<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { notesOf } from "../people";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const DEEPEST = 50;
	const saved = $derived(notesOf(story));
	let memo = $state(untrack(() => saved.memo));
	let text = $state(untrack(() => saved.authorNote.text));
	let depth = $state(untrack(() => saved.authorNote.depth));

	function saveMemo() {
		if (memo !== saved.memo) void app.patchStoryMeta(story.id, { memo: memo.trim() ? memo : undefined });
	}
	function saveNote() {
		depth = Math.max(0, Math.min(DEEPEST, Math.round(Number(depth) || 0)));
		if (text === saved.authorNote.text && depth === saved.authorNote.depth) return;
		void app.patchStoryMeta(story.id, { authorNote: text.trim() ? { text, depth } : undefined });
	}
</script>

<section>
	<h2>{t("side.memo")} <small>{t("side.memoHelp")}</small></h2>
	<textarea rows="4" bind:value={memo} aria-label={t("side.memo")} placeholder={t("side.memoPlaceholder")} onblur={saveMemo}></textarea>
</section>
<section>
	<h2>{t("side.authorNote")}</h2>
	<textarea class="sent" rows="4" bind:value={text} aria-label={t("side.authorNote")} placeholder={t("side.authorNotePlaceholder")} onblur={saveNote}></textarea>
	<label><span>{t("side.depth")}</span><input type="number" min="0" max={DEEPEST} bind:value={depth} onblur={saveNote} /></label>
	<p class="note">{t("side.depthHelp")}</p>
</section>

<style>
	/* Goes to the AI, unlike the memo. */
	section .sent {
		background: var(--accent-soft);
	}
	label {
		display: grid;
		grid-template-columns: 4rem 5.5rem;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
</style>
