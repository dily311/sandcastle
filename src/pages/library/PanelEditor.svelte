<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item, StatusPanelPreviewV1 } from "$/lib/bindings";
	import { parse } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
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
	const { commands, library } = useApp();
	const PREVIEW_WAIT = 180;
	const kinds = ["text", "number", "boolean"] as const;
	type VariableKind = (typeof kinds)[number];
	type UpdateMode = "native" | "regex_bridge";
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
		updateMode?: UpdateMode;
	}
	const DIAG_KEYS: Record<string, TextKey> = {
		unclosed_block: "panel.diag.unclosed_block",
		orphan_clause: "panel.diag.orphan_clause",
		orphan_branch: "panel.diag.orphan_clause",
		duplicate_else: "panel.diag.duplicate_else",
		invalid_branch: "panel.diag.duplicate_else",
		elif_after_else: "panel.diag.elif_after_else",
		invalid_expression: "panel.diag.invalid_expression",
		depth_exceeded: "panel.diag.depth_exceeded",
		template_depth: "panel.diag.depth_exceeded",
		token_limit_exceeded: "panel.diag.token_limit_exceeded",
		template_token_limit: "panel.diag.token_limit_exceeded",
		output_limit_exceeded: "panel.diag.output_limit_exceeded",
		output_limit: "panel.diag.output_limit_exceeded",
		template_limit: "panel.diag.output_limit_exceeded",
		blocked_in_address: "panel.diag.blocked_in_address",
		address_suppressed: "panel.diag.blocked_in_address",
		gauge_invalid_context: "panel.diag.gauge_invalid_context",
		gauge_context: "panel.diag.gauge_invalid_context",
		invalid_range: "panel.diag.invalid_range",
		invalid_percent: "panel.diag.invalid_range",
		invalid_tone: "panel.diag.invalid_tone",
	};
	const diagMessage = (code: string) => {
		const key = DIAG_KEYS[code];
		return key ? t(key) : t("panel.diag.unknown", { code });
	};
	const words = (value: unknown) => (value === null || value === undefined ? "" : String(value));
	const boolValue = (value: unknown) => (value === true || value === "true" ? "true" : value === false || value === "false" ? "false" : "");
	const start = untrack(() => parse(item.dataJson));
	const preserved = untrack(() => {
		const extra: Record<string, unknown> = {};
		if (Array.isArray(start.bridges) && start.bridges.length > 0) extra.bridges = start.bridges;
		if (typeof start.conversionId === "string" && start.conversionId) extra.conversionId = start.conversionId;
		if (typeof start.conversionFingerprint === "string" && start.conversionFingerprint) extra.conversionFingerprint = start.conversionFingerprint;
		return extra;
	});
	const read = (raw: Record<string, unknown>): Variable => {
		const kind = kinds.find(k => k === raw.kind) ?? "text";
		return {
			key: words(raw.key),
			description: words(raw.description),
			kind,
			value: kind === "boolean" ? boolValue(raw.default) : words(raw.default),
			min: words(raw.min),
			max: words(raw.max),
			maxStep: words(raw.maxStep),
			aiRead: raw.aiRead === true || raw.aiWrite === true,
			aiWrite: raw.aiWrite === true,
			updateMode: raw.updateMode === "regex_bridge" ? "regex_bridge" : raw.updateMode === "native" ? "native" : undefined,
		};
	};
	let variables = $state((Array.isArray(start.variables) ? start.variables : []).map(read));
	let template = $state(words(start.template));
	let preview = $state.raw<StatusPanelPreviewV1 | null>(null);
	let previewReq = 0;

	const number = (text: string) => (text.trim() !== "" && Number.isFinite(Number(text)) ? Number(text) : null);
	const valueOf = (v: Variable) =>
		v.kind === "boolean"
			? v.value === "true"
				? true
				: v.value === "false"
					? false
					: null
			: v.value.trim() === ""
				? null
				: v.kind === "number"
					? number(v.value)
					: v.value;
	/** Only what the engine would take. A name used twice, or none, is not saved yet. */
	const problem = $derived(variables.some(v => !v.key.trim() || /::|[{}<>]/.test(v.key)) ? t("panel.badName") : new Set(variables.map(v => v.key.trim())).size < variables.length ? t("panel.twice") : "");
	const written = $derived(
		JSON.stringify({
			...preserved,
			variables: variables.map(v => ({
				key: v.key.trim(),
				description: v.description,
				kind: v.kind,
				default: valueOf(v),
				min: v.kind === "number" ? number(v.min) : null,
				max: v.kind === "number" ? number(v.max) : null,
				maxStep: v.kind === "number" ? number(v.maxStep) : null,
				aiRead: v.aiRead || v.aiWrite,
				aiWrite: v.aiWrite,
				...(v.updateMode ? { updateMode: v.updateMode } : {}),
			})),
			template,
		}),
	);
	let last = untrack(() => written);
	async function save() {
		if (problem || written === last) return;
		last = written;
		if (!(await library.save(item, { dataJson: written }))) last = "";
	}
	autosave(() => written, save);

	$effect(() => {
		const payload = written;
		const active = template.trim().length > 0 && !problem;
		const charName = t("panel.char");
		const userName = t("panel.user");
		const id = ++previewReq;
		if (!active) {
			preview = null;
			return () => {
				previewReq++;
			};
		}
		const timer = setTimeout(() => {
			void commands.statusPanelPreviewV1(payload, charName, userName).then(
				result => {
					if (id === previewReq) preview = result;
				},
				() => {
					if (id === previewReq) preview = null;
				},
			);
		}, PREVIEW_WAIT);
		return () => {
			clearTimeout(timer);
			previewReq++;
		};
	});

	const boolOptions = $derived([
		{ value: "", label: t("panel.boolUnset") },
		{ value: "true", label: t("panel.boolTrue") },
		{ value: "false", label: t("panel.boolFalse") },
	]);
	const escapeHtml = (text: string) =>
		text
			.replace(/&/g, "&amp;")
			.replace(/</g, "&lt;")
			.replace(/>/g, "&gt;")
			.replace(/"/g, "&quot;")
			.replace(/'/g, "&#39;");
	const KEYWORDS = new Set(["and", "or", "not", "contains", "true", "false"]);
	const exprRef = (key: string) =>
		/[\s()!<>=&|"'\\]/.test(key) || KEYWORDS.has(key) || /^[+-]?\d/.test(key)
			? `getvar::"${key.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`
			: key;
	const firstKey = () => variables.find(v => v.key.trim())?.key.trim() || "hp";
	const firstNumberKey = () => variables.find(v => v.kind === "number" && v.key.trim())?.key.trim() || firstKey();
	function appendSnippet(snippet: string) {
		template = template.trim() ? `${template}\n${snippet}` : snippet;
	}
	const insertIf = () => appendSnippet(`{{#if ${exprRef(firstKey())}}}...{{else}}...{{/if}}`);
	const insertGauge = () => appendSnippet(`{{gauge::${firstNumberKey()}}}`);
	const insertPercent = () => appendSnippet(`{{percent::${firstNumberKey()}}}%`);
	const example = () => {
		const rows = variables
			.map(v => {
				const key = v.key.trim();
				if (!key) return "";
				const label = escapeHtml(key);
				if (v.kind === "number") {
					return `<div><b>${label}</b> {{gauge::${key}}} {{getvar::${key}}} ({{percent::${key}}}%)</div>`;
				}
				if (v.kind === "boolean") {
					return `<div><b>${label}</b> {{#if ${exprRef(key)}}}${escapeHtml(t("panel.boolTrue"))}{{else}}${escapeHtml(t("panel.boolFalse"))}{{/if}}</div>`;
				}
				return `<div><b>${label}</b> {{getvar::${key}}}</div>`;
			})
			.filter(Boolean);
		template = `<div style="display:grid;gap:4px">\n${rows.join("\n")}\n</div>`;
	};
</script>

<p>{t("library.status_panelHelp")}</p>
<section>
	<h3>{t("status.values")}</h3>
	{#each variables as variable, i (i)}
		<div class="variable">
			{#if variable.updateMode === "regex_bridge"}<span class="badge">{t("panel.bridgeManaged")}</span>{/if}
			<div class="top">
				<TextField label={t("status.name")} bind:value={variable.key} />
				<label class="kind"><span>{t("panel.kind")}</span><Select label={t("panel.kind")} value={variable.kind} options={kinds.map(k => ({ value: k, label: t(`panel.${k}`) }))} onchange={k => { variable.kind = k; if (k === "boolean" && variable.value !== "true" && variable.value !== "false") variable.value = ""; }} /></label>
				{#if variable.kind === "boolean"}
					<label class="kind"><span>{t("panel.first")}</span><Select label={t("panel.first")} value={variable.value === "true" || variable.value === "false" ? variable.value : ""} options={boolOptions} onchange={v => (variable.value = v)} /></label>
				{:else}
					<TextField label={t("panel.first")} bind:value={variable.value} />
				{/if}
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
	<div class="helpers">
		<Button onclick={insertIf}>{t("panel.insertIf")}</Button>
		<Button onclick={insertGauge}>{t("panel.insertGauge")}</Button>
		<Button onclick={insertPercent}>{t("panel.insertPercent")}</Button>
		{#if !template.trim() && variables.length}<Button onclick={example}>{t("panel.example")}</Button>{/if}
	</div>
	<p>{t("panel.templateHelp")}</p>
	<p>{t("panel.templateSyntaxHelp")}</p>
	{#if template.trim() && preview}
		<div class="preview"><Frame html={preview.html} title={t("card.preview")} mode="status-panel" /></div>
		{#if preview.truncated}<p class="truncated" role="status">{t("panel.previewTruncated")}</p>{/if}
		{#if preview.diagnostics.length > 0}
			<div class="diagnostics" role="status">
				<p class="diag-title">{t("panel.diagTitle", { count: String(preview.diagnostics.length) })}</p>
				<ul>
					{#each preview.diagnostics as diag, idx (`${idx}:${diag.code}:${diag.startByte}`)}
						<li class:error={diag.severity === "error"}>{diagMessage(diag.code)}</li>
					{/each}
				</ul>
			</div>
		{/if}
	{/if}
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
	.badge {
		align-self: flex-start;
		padding: var(--space-2) var(--space-8);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
	.top {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr)) auto;
		align-items: end;
		gap: var(--space-8);
	}
	.kind {
		min-width: 0;
	}
	.kind span {
		display: block;
		margin-bottom: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.kind :global(div),
	.kind :global(select) {
		width: 100%;
		min-width: 0;
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font: var(--text-body);
	}
	.helpers {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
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
	.truncated {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	.diagnostics {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-control);
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	.diag-title {
		color: inherit;
		font: var(--text-caption-strong);
	}
	.diagnostics ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding-left: var(--space-16);
	}
	.diagnostics li.error {
		font-weight: var(--weight-medium);
	}
</style>
