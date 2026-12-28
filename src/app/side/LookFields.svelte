<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Slider from "$/ui/Slider.svelte";
	import type { Look } from "../people";
	import { lookStyle } from "./look";

	/** `fonts` is off where the font is chosen beside it. */
	let { look = $bindable(), fonts = true }: { look: Look; fonts?: boolean } = $props();
</script>

<Slider label={t("look.size")} bind:value={look.size} min={80} max={150} step={5} rest={100} unset={t("look.normal")} />
<Slider label={t("look.width")} bind:value={look.width} min={28} max={64} step={1} rest={41} unset={t("look.normal")} />
<Slider label={t("look.line")} bind:value={look.line} min={1.3} max={2.3} step={0.05} rest={1.8} unset={t("look.normal")} />
{#if fonts}<div class="font"><span aria-hidden="true">{t("look.font")}</span><RadioGroup label={t("look.font")} value={look.font} options={[{ value: "sans", label: t("look.sans") }, { value: "serif", label: t("look.serif") }]} onchange={font => (look.font = font)} /></div>{/if}
<div class="sample" style={lookStyle(look)}><Markdown text={t("look.sample")} /></div>

<style>
	.font {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font: var(--text-body);
	}
	.sample {
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
</style>
