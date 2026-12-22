<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import { notesOf } from "../people";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const DEEPEST = 50;
	const saved = $derived(notesOf(story));
	let memo = $state(untrack(() => saved.memo));
	let text = $state(untrack(() => saved.authorNote.text));
	let depth = $state(untrack(() => saved.authorNote.depth));

	const deep = $derived(Math.max(0, Math.min(DEEPEST, Math.round(Number(depth) || 0))));

	/** One write for both, so that neither overwrites the other. */
	function save() {
		if (memo === saved.memo && text === saved.authorNote.text && (deep === saved.authorNote.depth || !text.trim())) return;
		void app.patchStoryMeta(story.id, { memo: memo.trim() ? memo : undefined, authorNote: text.trim() ? { text, depth: deep } : undefined });
	}
	autosave(() => [memo, text, deep], save);
</script>

<section>
	<h2>{t("side.memo")} <small>{t("side.memoHelp")}</small></h2>
	<textarea rows="4" bind:value={memo} aria-label={t("side.memo")} placeholder={t("side.memoPlaceholder")} onblur={save}></textarea>
</section>
<section>
	<h2>{t("side.authorNote")}</h2>
	<textarea class="sent" rows="4" bind:value={text} aria-label={t("side.authorNote")} placeholder={t("side.authorNotePlaceholder")} onblur={save}></textarea>
	<label><span>{t("side.depth")}</span><input type="number" min="0" max={DEEPEST} bind:value={depth} onblur={() => ((depth = deep), save())} /></label>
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
