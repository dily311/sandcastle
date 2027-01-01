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

	let { items, enabled, title = t("theme.snippets"), onapply }: { items: ThemeSnippet[]; enabled: boolean; title?: string; onapply: (items: ThemeSnippet[], enabled: boolean) => void } = $props();
	let draft = $state<ThemeSnippet[]>(untrack(() => readSnippets(items).map(item => ({ ...item, enabled: enabled && item.enabled }))));
	let editing = $state<string | null>(null);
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
		editing = crypto.randomUUID();
		draft.push({ id: editing, name: t("theme.snippetNew"), enabled: false, region: "message-name", source: "" });
	}
</script>

<Group {title}>


	{#each draft as item, index (item.id)}
		<div class="snippet">
			<Row label={item.name}><div class="actions"><Button aria-expanded={editing === item.id} onclick={() => (editing = editing === item.id ? null : item.id)}>{t("theme.snippetEdit")}</Button><Switch label={item.name} checked={item.enabled} onchange={on => (item.enabled = on)} /></div></Row>
			{#if editing === item.id}
			<div class="editor"><p class="help">{t("theme.snippetHelp")}</p>
			<TextField label={t("providers.name")} bind:value={item.name} />
			<Select label={t("theme.snippetRegion")} value={item.region} options={snippetRegions.map(value => ({ value, label: t(`theme.snippetRegion.${value}`) }))} onchange={value => (item.region = value)} />
			<TextField label={t("theme.snippetDeclarations")} rows={3} bind:value={item.source} />
			{#if compileDeclarations(item.source) === null}<p role="alert">{t("theme.snippetInvalid")}</p>{/if}
			<div class="actions">

				<Button disabled={index === 0} onclick={() => move(index, -1)}>{t("theme.snippetUp")}</Button>
				<Button disabled={index === draft.length - 1} onclick={() => move(index, 1)}>{t("theme.snippetDown")}</Button>
				<Button onclick={() => (draft = draft.filter(x => x.id !== item.id))}>{t("stories.deleteConfirm")}</Button>
			</div>
			</div>
			{/if}
		</div>
	{/each}
	<div class="sample" aria-label={t("theme.preview")}>
		<b style={snippetStyle(draft, "message-name", true)}>{t("theme.samplePerson")}</b>
		<p style={snippetStyle(draft, "message-text", true)}>{t("theme.sampleOther")}</p>
	</div>
	<div class="actions">
		<Button disabled={draft.length >= 20} onclick={add}>{t("theme.snippetNew")}</Button>
		<Button onclick={() => { draft = readSnippets(items).map(item => ({ ...item, enabled: false })); onapply(readSnippets(draft), false); }}>{t("theme.snippetsDisable")}</Button>
		<Button look="primary" disabled={!valid} onclick={() => onapply(readSnippets(draft), draft.some(item => item.enabled))}>{t("theme.snippetsApply")}</Button>
	</div>
</Group>
<style>
	.editor, .sample {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8);
		background: var(--color-main);
		border-radius: var(--radius-control);
	}
	.help { font: var(--text-caption); color: var(--color-text-soft); }
	.actions {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-4);
	}
</style>
