<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import { compileDeclarations, readSnippets, snippetStyle, snippetRegions, type ThemeSnippet } from "$/app/themeSnippets";
	import Button from "$/ui/Button.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	let { items, enabled, onapply }: { items: ThemeSnippet[]; enabled: boolean; onapply: (items: ThemeSnippet[], enabled: boolean) => void } = $props();
	let draft = $state<ThemeSnippet[]>(untrack(() => readSnippets(items)));
	let master = $state(untrack(() => enabled));
	const valid = $derived(draft.every(item => item.name.trim() && compileDeclarations(item.source) !== null));
	function move(index: number, by: number) {
		const next = index + by;
		if (next < 0 || next >= draft.length) return;
		const copy = [...draft];
		[copy[index], copy[next]] = [copy[next], copy[index]];
		draft = copy;
	}
	function add() {
		if (draft.length >= 20) return;
		draft.push({ id: crypto.randomUUID(), name: t("theme.snippetNew"), enabled: false, region: "message-name", source: "" });
	}
</script>

<Group title={t("theme.snippets")}>
	<p>{t("theme.snippetHelp")}</p>
	<Row label={t("theme.snippetsEnabled")}><Switch label={t("theme.snippetsEnabled")} checked={master} onchange={on => (master = on)} /></Row>
	{#each draft as item, index (item.id)}
		<div class="snippet">
			<TextField label={t("providers.name")} bind:value={item.name} />
			<Select label={t("theme.snippetRegion")} value={item.region} options={snippetRegions.map(value => ({ value, label: t(`theme.snippetRegion.${value}`) }))} onchange={value => (item.region = value)} />
			<TextField label={t("theme.snippetDeclarations")} rows={3} bind:value={item.source} />
			{#if compileDeclarations(item.source) === null}<p role="alert">{t("theme.snippetInvalid")}</p>{/if}
			<div class="actions">
				<Switch label={t("theme.snippetEnabled")} checked={item.enabled} onchange={on => (item.enabled = on)} />
				<Button disabled={index === 0} onclick={() => move(index, -1)}>{t("theme.snippetUp")}</Button>
				<Button disabled={index === draft.length - 1} onclick={() => move(index, 1)}>{t("theme.snippetDown")}</Button>
				<Button onclick={() => (draft = draft.filter(x => x.id !== item.id))}>{t("stories.deleteConfirm")}</Button>
			</div>
		</div>
	{/each}
	<div class="sample" aria-label={t("theme.preview")}>
		<b style={snippetStyle(draft, "message-name", master)}>{t("theme.samplePerson")}</b>
		<p style={snippetStyle(draft, "message-text", master)}>{t("theme.sampleOther")}</p>
	</div>
	<div class="actions">
		<Button disabled={draft.length >= 20} onclick={add}>{t("theme.snippetNew")}</Button>
		<Button onclick={() => { master = false; onapply(readSnippets(items), false); }}>{t("theme.snippetsDisable")}</Button>
		<Button disabled={!valid} onclick={() => onapply(readSnippets(draft), master)}>{t("theme.snippetsApply")}</Button>
	</div>
</Group>
<style>
	.snippet, .sample {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8);
		background: var(--color-sunken);
		border-radius: var(--radius-control);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
</style>
