<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Slider from "$/ui/Slider.svelte";
	import { lookOf } from "../people";
	import { useApp } from "../state.svelte";
	import { lookStyle } from "./look";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));
	const changed = $derived(look.size !== null || look.width !== null || look.line !== null || look.font !== "sans");

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: changed ? $state.snapshot(look) : undefined });
	}
	autosave(() => JSON.stringify(look), save);
</script>

<Panel>
	<section>
		<h2>{t("look.text")}</h2>
		<Slider label={t("look.size")} bind:value={look.size} min={80} max={150} step={5} rest={100} unset={t("look.normal")} />
		<Slider label={t("look.width")} bind:value={look.width} min={28} max={64} step={1} rest={41} unset={t("look.normal")} />
		<Slider label={t("look.line")} bind:value={look.line} min={1.3} max={2.3} step={0.05} rest={1.8} unset={t("look.normal")} />
		<div class="font"><span aria-hidden="true">{t("look.font")}</span><RadioGroup label={t("look.font")} value={look.font} options={[{ value: "sans", label: t("look.sans") }, { value: "serif", label: t("look.serif") }]} onchange={font => (look.font = font)} /></div>
	</section>
	<div class="sample" style={lookStyle(look)}><Markdown text={t("look.sample")} /></div>
	<p class="note">{t("look.help")}</p>
	<Button disabled={!changed} onclick={() => (look = { size: null, width: null, line: null, font: "sans" })}><Icon name="refresh" small />{t("common.reset")}</Button>
</Panel>

<style>
	.font {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--fs-secondary);
	}
	.sample {
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
</style>
