<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Slider from "$/ui/Slider.svelte";
	import type { Look } from "../people";
	import { lookStyle } from "./look";

	let { look = $bindable() }: { look: Look } = $props();
</script>

<Slider label={t("look.size")} bind:value={look.size} min={80} max={150} step={5} rest={100} unset={t("look.normal")} />
<Slider label={t("look.width")} bind:value={look.width} min={28} max={64} step={1} rest={42.5} unset={t("look.normal")} />
<Slider label={t("look.line")} bind:value={look.line} min={1.3} max={2.6} step={0.05} rest={2.05} unset={t("look.normal")} />
<div class="font"><span aria-hidden="true">{t("look.font")}</span><RadioGroup label={t("look.font")} value={look.font} options={[{ value: "sans", label: t("look.sans") }, { value: "serif", label: t("look.serif") }]} onchange={font => (look.font = font)} /></div>
<div class="sample" style={lookStyle(look)}><Markdown text={t("look.sample")} /></div>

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
