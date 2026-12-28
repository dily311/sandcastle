<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Select from "$/ui/Select.svelte";
	import Slider from "$/ui/Slider.svelte";
	import type { Look } from "../people";
	import { lookStyle } from "./look";

	/** `fonts` is off in the settings, where fonts are chosen beside it and no story is in sight. */
	let { look = $bindable(), fonts = true }: { look: Look; fonts?: boolean } = $props();
</script>

<Slider label={t("look.size")} bind:value={look.size} min={80} max={150} step={5} rest={100} unset={t("look.normal")} />
<Slider label={t("look.width")} bind:value={look.width} min={28} max={64} step={1} rest={41} unset={t("look.normal")} />
<Slider label={t("look.line")} bind:value={look.line} min={1.3} max={2.3} step={0.05} rest={1.8} unset={t("look.normal")} />
{#if fonts}<div class="row"><span aria-hidden="true">{t("look.font")}</span><Select label={t("look.font")} value={look.font} options={[{ value: "sans", label: t("look.sans") }, { value: "serif", label: t("look.serif") }]} onchange={font => (look.font = font)} /></div>
{:else}<div class="sample" style={lookStyle(look)}><Markdown text={t("look.sample")} /></div>{/if}

<style>
	.sample {
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
</style>
