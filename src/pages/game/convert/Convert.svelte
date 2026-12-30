<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { chapterName } from "$/app/side/chapters";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { createConverter } from "./converter.svelte";

	/** Lets a model stage a chapter. How many calls that takes is said before the first one. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const work = createConverter(app, () => story);
	const choice = $derived(app.generation(untrack(() => story.id)));
	$effect(() => () => work.stop());
</script>

<p>{t("game.convertHelp")}</p>
{#if work.chapters.length}
	<Select label={t("game.convertChapter")} value={work.chosen ?? ""} options={work.chapters.map((c, i) => ({ value: c.seq, label: `${i + 1}. ${chapterName(story, c)}` }))} onchange={seq => void work.pick(seq)} />
{/if}
<p role="status">{t("game.convertDone", { made: String(work.made), total: String(work.total) })}{#if work.left && !work.running} {t("game.convertCalls", { count: String(work.calls) })}{/if}</p>
{#if work.made && !work.running}<label class="again"><span>{t("game.convertAgain")}</span><Switch label={t("game.convertAgain")} checked={work.again} onchange={on => (work.again = on)} /></label>{/if}
<div class="acts">
	{#if work.running}
		<Button onclick={work.stop}>{t("game.convertStop")}</Button>
	{:else}
		{#if work.made}<Button onclick={work.clear}>{t("game.convertClear")}</Button>{/if}
		<Button look="primary" disabled={!work.left || !choice} onclick={work.start}>{t("game.convertStart")}</Button>
	{/if}
</div>
{#if !choice}<p>{t("story.noProvider")}</p>{/if}
{#if work.missing.length && !work.running}
	<section aria-label={t("game.convertMissing")}>
		<h4>{t("game.convertMissing")}</h4>
		<ul>{#each work.missing as one (one)}<li>{one}</li>{/each}</ul>
	</section>
{/if}

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.again,
	.acts {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.acts {
		justify-content: flex-end;
	}
	h4 {
		margin: 0;
		font: var(--text-body-strong);
	}
	ul {
		margin: 0;
		padding-left: var(--space-20);
	}
</style>
