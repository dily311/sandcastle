<script lang="ts">
	import { untrack } from "svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	/** How the reasoning of one model is told from its answers. */
	let { model }: { model: string } = $props();
	const app = useApp();
	const reasoning = $derived(app.settings?.reasoning);
	const saved = $derived(reasoning?.formats[model]);
	let own = $state(false);
	let open = $state("");
	let close = $state("");
	$effect(() => {
		void model;
		untrack(() => {
			own = !!saved;
			open = saved?.open ?? "";
			close = saved?.close ?? "";
		});
	});
	/** Half a format is kept only here, until the other half is written. */
	function save() {
		if (!reasoning) return;
		const formats = { ...reasoning.formats };
		if (own && open.trim() && close.trim()) formats[model] = { open, close };
		else delete formats[model];
		void app.change({ reasoning: { ...reasoning, formats } });
	}
</script>

<Row field label={t("reasoning.format")} help={t(own ? "reasoning.ownHelp" : "reasoning.autoHelp")}>
	<Select label={t("reasoning.format")} value={own ? "own" : "auto"} options={[{ value: "auto", label: t("reasoning.auto") }, { value: "own", label: t("reasoning.own") }]} onchange={value => ((own = value === "own"), save())} />
</Row>
{#if own}
	<div>
		<TextField label={t("reasoning.open")} placeholder="◁think▷" bind:value={open} maxlength={100} onchange={save} />
		<TextField label={t("reasoning.close")} placeholder="◁/think▷" bind:value={close} maxlength={100} onchange={save} />
	</div>
{/if}

<style>
	div {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-12);
		padding-bottom: var(--space-12);
	}
</style>
