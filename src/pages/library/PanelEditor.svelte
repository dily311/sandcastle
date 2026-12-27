<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { parse } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Frame from "$/ui/Frame.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";

	/** Values a story keeps, and the panel that shows them. */
	let { item }: { item: Item } = $props();
	const { library } = useApp();
	const kinds = ["text", "number", "boolean"] as const;
	type VariableKind = (typeof kinds)[number];
	interface Variable {
		key: string;
		description: string;
		kind: VariableKind;
		value: string;
		min: string;
		max: string;
		maxStep: string;
		aiRead: boolean;
		aiWrite: boolean;
	}
	const words = (value: unknown) => (value === null || value === undefined ? "" : String(value));
	const start = untrack(() => parse(item.dataJson));
	const read = (raw: Record<string, unknown>): Variable => ({ key: words(raw.key), description: words(raw.description), kind: kinds.find(k => k === raw.kind) ?? "text", value: words(raw.default), min: words(raw.min), max: words(raw.max), maxStep: words(raw.maxStep), aiRead: raw.aiRead === true || raw.aiWrite === true, aiWrite: raw.aiWrite === true });
	let variables = $state((Array.isArray(start.variables) ? start.variables : []).map(read));
	let template = $state(words(start.template));

	const number = (text: string) => (text.trim() !== "" && Number.isFinite(Number(text)) ? Number(text) : null);
	const valueOf = (v: Variable) => (v.value.trim() === "" ? null : v.kind === "number" ? number(v.value) : v.kind === "boolean" ? v.value === "true" : v.value);
	/** Only what the engine would take. A name used twice, or none, is not saved yet. */
	const problem = $derived(variables.some(v => !v.key.trim() || /::|[{}<>]/.test(v.key)) ? t("panel.badName") : new Set(variables.map(v => v.key.trim())).size < variables.length ? t("panel.twice") : "");
	const written = $derived(JSON.stringify({ variables: variables.map(v => ({ key: v.key.trim(), description: v.description, kind: v.kind, default: valueOf(v), min: v.kind === "number" ? number(v.min) : null, max: v.kind === "number" ? number(v.max) : null, maxStep: v.kind === "number" ? number(v.maxStep) : null, aiRead: v.aiRead || v.aiWrite, aiWrite: v.aiWrite })), template }));
	let last = untrack(() => written);
	async function save() {
		if (problem || written === last) return;
		last = written;
		if (!(await library.save(item, { dataJson: written }))) last = "";
	}
	autosave(() => written, save);

	const escaped = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;");
	/** Filled with the first values, to see how it looks. */
	const sample = $derived(template.replace(/\{\{getvar::([^}]+)\}\}/g, (_, key: string) => escaped(variables.find(v => v.key.trim() === key.trim())?.value ?? "")).replaceAll("{{char}}", t("panel.char")).replaceAll("{{user}}", t("panel.user")));
	const example = () => (template = `<div style="display:grid;gap:4px">\n${variables.map(v => `<div><b>${v.key}</b> {{getvar::${v.key}}}</div>`).join("\n")}\n</div>`);
</script>

<p>{t("library.status_panelHelp")}</p>
<section>
	<h3>{t("status.values")}</h3>
	{#each variables as variable, i (i)}
		<div class="variable">
			<div class="top">
				<TextField label={t("status.name")} bind:value={variable.key} />
				<label class="kind"><span>{t("panel.kind")}</span><Select label={t("panel.kind")} value={variable.kind} options={kinds.map(k => ({ value: k, label: t(`panel.${k}`) }))} onchange={k => (variable.kind = k)} /></label>
				<TextField label={t("panel.first")} placeholder={variable.kind === "boolean" ? "true / false" : ""} bind:value={variable.value} />
				<IconButton icon="close" label={t("side.delete", { name: variable.key })} onclick={() => variables.splice(i, 1)} />
			</div>
			<TextField label={t("panel.about")} placeholder={t("panel.aboutPlaceholder")} bind:value={variable.description} />
			{#if variable.kind === "number"}<div class="top"><TextField label={t("panel.min")} inputmode="decimal" bind:value={variable.min} /><TextField label={t("panel.max")} inputmode="decimal" bind:value={variable.max} /><TextField label={t("panel.step")} inputmode="decimal" bind:value={variable.maxStep} /></div>{/if}
			<div class="line"><span aria-hidden="true">{t("panel.aiRead")}</span><Switch label={t("panel.aiRead")} checked={variable.aiRead} onchange={on => ((variable.aiRead = on), on || (variable.aiWrite = false))} /></div>
			<div class="line"><span aria-hidden="true">{t("panel.aiWrite")}</span><Switch label={t("panel.aiWrite")} checked={variable.aiWrite} onchange={on => ((variable.aiWrite = on), on && (variable.aiRead = true))} /></div>
		</div>
	{/each}
	{#if problem}<p role="alert" class="problem">{problem}</p>{/if}
	<div><Button onclick={() => variables.push(read({ aiRead: true, aiWrite: true }))}><Icon name="plus" small />{t("status.add")}</Button></div>
</section>
<section>
	<h3>{t("panel.template")}</h3>
	<TextField label={t("panel.template")} bare rows={8} placeholder={"<b>{{char}}</b> {{getvar::hp}}"} bind:value={template} />
	<p>{t("panel.templateHelp")}</p>
	{#if !template.trim() && variables.length}<div><Button onclick={example}>{t("panel.example")}</Button></div>{/if}
	{#if template.trim()}<div class="preview"><Frame html={sample} title={t("card.preview")} /></div>{/if}
</section>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	h3 {
		font-weight: var(--weight-strong);
	}
	.variable {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.top {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr)) auto;
		align-items: end;
		gap: var(--space-8);
	}
	.kind span {
		display: block;
		margin-bottom: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font: var(--text-body);
	}
	.problem {
		color: var(--color-danger-text);
	}
	.preview {
		padding: var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
</style>
