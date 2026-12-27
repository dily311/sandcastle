<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Hint from "$/ui/Hint.svelte";
	import { notesOf } from "../people";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const id = $props.id();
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
	<h2>{t("side.memo")}</h2>
	<textarea rows="4" bind:value={memo} aria-label={t("side.memo")} placeholder={t("side.memoPlaceholder")} onblur={save}></textarea>
</section>
<section>
	<h2>{t("side.authorNote")}</h2>
	<textarea rows="4" bind:value={text} aria-label={t("side.authorNote")} placeholder={t("side.authorNotePlaceholder")} onblur={save}></textarea>
	<div class="depth"><span><label for="{id}-depth">{t("side.depth")}</label><Hint label={t("side.aboutDepth")} text={t("side.depthHelp")} /></span><input id="{id}-depth" type="number" min="0" max={DEEPEST} bind:value={depth} onblur={() => ((depth = deep), save())} /></div>
</section>

<style>
	.depth {
		display: grid;
		grid-template-columns: 4rem 5.5rem;
		align-items: center;
		gap: var(--space-8);
		font: var(--text-body);
	}
	.depth span {
		display: flex;
		align-items: center;
	}
	.depth :global(button[aria-haspopup]) {
		width: 1.5rem;
		height: var(--height-control-small);
	}
	.depth :global(button[aria-haspopup] .icon) {
		width: 0.875rem;
		height: 0.875rem;
	}
</style>
