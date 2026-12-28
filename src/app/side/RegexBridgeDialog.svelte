<script lang="ts">
	import type {
		RegexBridgePlanV1_Serialize,
		RegexBridgeSampleV1,
		RegexBridgeWarningV1,
		RegexConvertModeV1,
		RegexConvertResultV1,
		StatusPanelPreviewV1,
	} from "$/lib/bindings";
	import { codeOf, explain } from "$/i18n/errors";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Frame from "$/ui/Frame.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { useApp } from "../state.svelte";

	const KINDS = ["text", "number", "boolean"] as const;
	type VariableKind = (typeof KINDS)[number];
	type UpdateMode = "native" | "regex_bridge";

	interface EditableVariable {
		key: string;
		description: string;
		kind: VariableKind;
		value: string;
		min: string;
		max: string;
		maxStep: string;
		aiRead: boolean;
		aiWrite: boolean;
		updateMode: UpdateMode;
		groupIndex: number | null;
	}

	interface RawCapture {
		groupIndex: number;
		key: string;
	}

	interface RawBridgeRule {
		id: string;
		sourceItemId?: string;
		sourceHash?: string;
		findRegex: string;
		trimStrings?: string[];
		substituteRegex?: unknown;
		minDepth?: number;
		maxDepth?: number;
		captures: RawCapture[];
		stripMatch?: boolean;
	}

	const DIAG_KEYS: Record<string, TextKey> = {
		unclosed_block: "panel.diag.unclosed_block",
		orphan_clause: "panel.diag.orphan_clause",
		duplicate_else: "panel.diag.duplicate_else",
		elif_after_else: "panel.diag.elif_after_else",
		invalid_expression: "panel.diag.invalid_expression",
		depth_exceeded: "panel.diag.depth_exceeded",
		token_limit_exceeded: "panel.diag.token_limit_exceeded",
		output_limit_exceeded: "panel.diag.output_limit_exceeded",
		blocked_in_address: "panel.diag.blocked_in_address",
		gauge_invalid_context: "panel.diag.gauge_invalid_context",
		invalid_range: "panel.diag.invalid_range",
		invalid_tone: "panel.diag.invalid_tone",
	};

	const SAMPLE_DEBOUNCE = 250;
	const PREVIEW_DEBOUNCE = 150;

	let {
		itemId,
		scriptIndex,
		onclose,
		onconverted,
	}: {
		itemId: string;
		scriptIndex: number;
		onclose: () => void;
		onconverted?: (result: RegexConvertResultV1) => void;
	} = $props();

	const app = useApp();

	let plan = $state.raw<RegexBridgePlanV1_Serialize | null>(null);
	let loading = $state(true);
	let loadError = $state("");
	let staleNotice = $state("");
	let saving = $state(false);
	let panelName = $state("");
	let mode = $state<RegexConvertModeV1>("bridge");
	let disableOriginal = $state(false);
	let variables = $state<EditableVariable[]>([]);
	let template = $state("");
	let bridgeBase = $state.raw<RawBridgeRule | null>(null);
	let sampleText = $state("");
	let sampleResult = $state.raw<RegexBridgeSampleV1 | null>(null);
	let preview = $state.raw<StatusPanelPreviewV1 | null>(null);

	let conversionId = crypto.randomUUID();
	let submittedFingerprint: string | null = null;
	let analyzeTurn = 0;
	let sampleTurn = 0;
	let previewTurn = 0;

	const words = (value: unknown) => (value === null || value === undefined ? "" : String(value));
	const parseNum = (text: string) => (text.trim() !== "" && Number.isFinite(Number(text)) ? Number(text) : null);
	const valueOf = (v: EditableVariable) => {
		if (v.value.trim() === "") return null;
		if (v.kind === "number") return parseNum(v.value);
		if (v.kind === "boolean") return v.value === "true" ? true : v.value === "false" ? false : null;
		return v.value;
	};

	const isBridgeBlockedFor = (p: RegexBridgePlanV1_Serialize, rule: RawBridgeRule | null) =>
		p.eligibility === "template_only"
		|| p.eligibility === "unsupported"
		|| p.warnings.includes("macro_mode_raw")
		|| !rule;

	const defaultDisableOriginal = (p: RegexBridgePlanV1_Serialize, m: RegexConvertModeV1) => {
		if (m === "pure") return true;
		return !(p.markdownOnly && !p.promptOnly);
	};

	function hydratePlan(next: RegexBridgePlanV1_Serialize) {
		let parsed: Record<string, unknown> = {};
		try {
			const raw: unknown = JSON.parse(next.panelJson);
			if (raw && typeof raw === "object") parsed = raw as Record<string, unknown>;
		} catch {
			parsed = {};
		}
		const rawBridges = Array.isArray(parsed.bridges) ? (parsed.bridges as RawBridgeRule[]) : [];
		const firstBridge = rawBridges[0] ?? null;
		const captureByKey = new Map<string, number>();
		if (firstBridge && Array.isArray(firstBridge.captures)) {
			for (const cap of firstBridge.captures) {
				if (typeof cap?.key === "string" && typeof cap?.groupIndex === "number" && !captureByKey.has(cap.key)) {
					captureByKey.set(cap.key, cap.groupIndex);
				}
			}
		}
		const rawVars = Array.isArray(parsed.variables) ? (parsed.variables as Record<string, unknown>[]) : [];
		variables = rawVars.map(raw => {
			const key = words(raw.key);
			const groupIndex = captureByKey.get(key) ?? null;
			const kind = KINDS.find(k => k === raw.kind) ?? "text";
			const aiWrite = raw.aiWrite === true;
			const aiRead = raw.aiRead === true || aiWrite;
			const updateMode: UpdateMode = raw.updateMode === "regex_bridge" ? "regex_bridge" : "native";
			return {
				key,
				description: words(raw.description),
				kind,
				value: words(raw.default),
				min: words(raw.min),
				max: words(raw.max),
				maxStep: words(raw.maxStep),
				aiRead,
				aiWrite,
				updateMode,
				groupIndex,
			};
		});
		template = words(parsed.template);
		bridgeBase = firstBridge;
		panelName = next.name;
		const nextMode: RegexConvertModeV1 = isBridgeBlockedFor(next, firstBridge) ? "pure" : "bridge";
		mode = nextMode;
		disableOriginal = defaultDisableOriginal(next, nextMode);
		sampleResult = next.sample;
		plan = next;
	}

	async function loadPlan(sample: string | null) {
		const mine = ++analyzeTurn;
		loading = true;
		loadError = "";
		try {
			const next = await app.commands.regexAnalyzeStatusPanelV1(itemId, scriptIndex, sample);
			if (mine !== analyzeTurn) return;
			hydratePlan(next);
		} catch (error) {
			if (mine !== analyzeTurn) return;
			loadError = explain(error);
		} finally {
			if (mine === analyzeTurn) loading = false;
		}
	}

	$effect(() => {
		void itemId;
		void scriptIndex;
		staleNotice = "";
		preview = null;
		sampleText = "";
		sampleResult = null;
		conversionId = crypto.randomUUID();
		submittedFingerprint = null;
		void loadPlan(null);
	});

	$effect(() => {
		const currentPlan = plan;
		const text = sampleText.trim();
		const mine = ++sampleTurn;
		if (!currentPlan) return;
		if (!text) {
			sampleResult = null;
			return;
		}
		const timer = setTimeout(async () => {
			try {
				const next = await app.commands.regexAnalyzeStatusPanelV1(itemId, scriptIndex, text);
				if (mine === sampleTurn) sampleResult = next.sample;
			} catch {
				if (mine === sampleTurn) sampleResult = null;
			}
		}, SAMPLE_DEBOUNCE);
		return () => clearTimeout(timer);
	});

	const bridgeBlocked = $derived(plan ? isBridgeBlockedFor(plan, bridgeBase) : true);
	const problem = $derived(
		variables.some(v => !v.key.trim() || /::|[{}<>]/.test(v.key))
			? t("panel.badName")
			: new Set(variables.map(v => v.key.trim())).size < variables.length
				? t("panel.twice")
				: "",
	);

	const builtPanel = $derived.by(() => {
		const serializedVars = variables.map(v => {
			const key = v.key.trim();
			const bridgeLinked = mode === "bridge" && v.groupIndex !== null && v.aiWrite && v.updateMode === "regex_bridge";
			return {
				key,
				description: v.description,
				kind: v.kind,
				default: valueOf(v),
				min: v.kind === "number" ? parseNum(v.min) : null,
				max: v.kind === "number" ? parseNum(v.max) : null,
				maxStep: v.kind === "number" ? parseNum(v.maxStep) : null,
				aiRead: v.aiRead || v.aiWrite,
				aiWrite: v.aiWrite,
				updateMode: mode === "pure" ? ("native" as const) : bridgeLinked ? ("regex_bridge" as const) : ("native" as const),
			};
		});
		const captures =
			mode === "bridge" && bridgeBase
				? variables
						.filter(v => v.groupIndex !== null && v.aiWrite && v.updateMode === "regex_bridge" && v.key.trim())
						.map(v => ({ groupIndex: v.groupIndex!, key: v.key.trim() }))
				: [];
		const bridges = mode === "bridge" && bridgeBase ? [{ ...bridgeBase, captures }] : [];
		return {
			variables: serializedVars,
			template,
			...(bridges.length ? { bridges } : {}),
		};
	});

	const panelJson = $derived(JSON.stringify(builtPanel));

	$effect(() => {
		const currentPlan = plan;
		const json = panelJson;
		const mine = ++previewTurn;
		if (!currentPlan || loading) return;
		const run = async () => {
			try {
				const out = await app.commands.statusPanelPreviewV1(json, t("panel.char"), t("panel.user"));
				if (mine === previewTurn) preview = out;
			} catch {
				// Keep the last valid preview if rendering fails transiently.
			}
		};
		if (preview === null) {
			void run();
			return;
		}
		const timer = setTimeout(() => void run(), PREVIEW_DEBOUNCE);
		return () => clearTimeout(timer);
	});

	const canSubmit = $derived(
		Boolean(plan)
			&& !loading
			&& !saving
			&& !problem
			&& plan?.eligibility !== "unsupported"
			&& (mode === "pure" || (!bridgeBlocked && Boolean(builtPanel.bridges?.[0]?.captures.length))),
	);

	function selectMode(nextMode: RegexConvertModeV1) {
		if (nextMode === "bridge" && bridgeBlocked) return;
		mode = nextMode;
		if (plan) disableOriginal = defaultDisableOriginal(plan, nextMode);
	}

	function addVariable() {
		variables.push({
			key: "",
			description: "",
			kind: "text",
			value: "",
			min: "",
			max: "",
			maxStep: "",
			aiRead: true,
			aiWrite: true,
			updateMode: "native",
			groupIndex: null,
		});
	}

	const warningLabel = (code: RegexBridgeWarningV1) => t(`regexBridge.warning.${code}`);
	const eligibilityLabel = (value: RegexBridgePlanV1_Serialize["eligibility"]) => t(`regexBridge.eligibility.${value}`);
	const diagLabel = (code: string) => (code in DIAG_KEYS ? t(DIAG_KEYS[code]) : t("panel.diag.unknown", { code }));

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!plan || !canSubmit) return;
		saving = true;
		staleNotice = "";
		const fp = JSON.stringify({ mode, panelJson, disableOriginal });
		if (submittedFingerprint !== null && submittedFingerprint !== fp) {
			conversionId = crypto.randomUUID();
		}
		submittedFingerprint = fp;
		const activePlan = plan;
		const desiredName = panelName.trim();
		try {
			const result = await app.commands.regexConvertToStatusPanelV1({
				sourceItemId: itemId,
				scriptIndex,
				conversionId,
				expectedSourceHash: activePlan.sourceHash,
				mode,
				panelJson,
				disableOriginal,
			});
			await app.library.load();
			if (desiredName && desiredName !== activePlan.name) {
				const created = app.library.get(result.panelItemId);
				if (created) await app.library.save(created, { name: desiredName });
			}
			app.touch();
			showInfo(t("regexBridge.converted"));
			onconverted?.(result);
			onclose();
		} catch (error) {
			if (codeOf(error) === "CONFLICT") {
				conversionId = crypto.randomUUID();
				submittedFingerprint = null;
				await loadPlan(sampleText.trim() || null);
				staleNotice = t("regexBridge.stale");
			} else {
				showError(t("error.save"), error);
			}
		} finally {
			saving = false;
		}
	}
</script>

<Dialog title={t("regexBridge.title")} wide {onclose}>
	{#if loading && !plan}
		<p class="soft">{t("start.waiting")}</p>
	{:else if loadError && !plan}
		<p role="alert" class="problem">{loadError}</p>
		<div class="actions"><Button onclick={onclose}>{t("common.close")}</Button></div>
	{:else if plan}
		<form onsubmit={submit}>
			<div class="summary">
				<TextField label={t("regexBridge.panelName")} bind:value={panelName} />
				<span class="badge" data-eligibility={plan.eligibility}>{eligibilityLabel(plan.eligibility)}</span>
			</div>

			{#if staleNotice}
				<p role="alert" class="notice-warn">{staleNotice}</p>
			{/if}

			{#if plan.warnings.length}
				<section class="callout" aria-label={t("regexBridge.warnings")}>
					<h3>{t("regexBridge.warnings")}</h3>
					<ul>
						{#each plan.warnings as warning (warning)}
							<li>{warningLabel(warning)}</li>
						{/each}
					</ul>
				</section>
			{/if}

			<fieldset class="modes">
				<legend>{t("regexBridge.mode")}</legend>
				<label class="mode" class:disabled={bridgeBlocked}>
					<input
						type="radio"
						name="regex-bridge-mode"
						value="bridge"
						checked={mode === "bridge"}
						disabled={bridgeBlocked}
						onchange={() => selectMode("bridge")}
					/>
					<span class="mode-text">
						<strong>{t("regexBridge.modeBridge")}</strong>
						<small>{t("regexBridge.modeBridgeHelp")}</small>
					</span>
				</label>
				<label class="mode">
					<input
						type="radio"
						name="regex-bridge-mode"
						value="pure"
						checked={mode === "pure"}
						onchange={() => selectMode("pure")}
					/>
					<span class="mode-text">
						<strong>{t("regexBridge.modePure")}</strong>
						<small>{t("regexBridge.modePureHelp")}</small>
					</span>
				</label>
			</fieldset>

			<div class="toggle-block">
				<div class="line">
					<span aria-hidden="true">{t("regexBridge.disableOriginal")}</span>
					<Switch label={t("regexBridge.disableOriginal")} checked={disableOriginal} onchange={on => (disableOriginal = on)} />
				</div>
				{#if mode === "bridge" && plan.markdownOnly && !plan.promptOnly}
					<p class="soft">{t("regexBridge.keepDisplayHint")}</p>
				{/if}
			</div>

			<section class="group">
				<h3>{t("status.values")}</h3>
				{#each variables as variable, i (i)}
					<div class="variable">
						<div class="top">
							<TextField label={t("status.name")} bind:value={variable.key} />
							<label class="kind">
								<span>{t("panel.kind")}</span>
								<Select
									label={t("panel.kind")}
									value={variable.kind}
									options={KINDS.map(k => ({ value: k, label: t(`panel.${k}`) }))}
									onchange={k => {
										variable.kind = k;
										if (k === "boolean" && variable.value !== "true" && variable.value !== "false") variable.value = "";
									}}
								/>
							</label>
							{#if variable.kind === "boolean"}
								<label class="kind">
									<span>{t("panel.first")}</span>
									<Select
										label={t("panel.first")}
										value={variable.value === "true" || variable.value === "false" ? variable.value : ""}
										options={[
											{ value: "", label: t("panel.boolUnset") },
											{ value: "true", label: t("panel.boolTrue") },
											{ value: "false", label: t("panel.boolFalse") },
										]}
										onchange={v => (variable.value = v)}
									/>
								</label>
							{:else}
								<TextField label={t("panel.first")} inputmode={variable.kind === "number" ? "decimal" : undefined} bind:value={variable.value} />
							{/if}
							<IconButton icon="close" label={t("side.delete", { name: variable.key })} onclick={() => variables.splice(i, 1)} />
						</div>
						{#if variable.kind === "number"}
							<div class="limits">
								<TextField label={t("panel.min")} inputmode="decimal" bind:value={variable.min} />
								<TextField label={t("panel.max")} inputmode="decimal" bind:value={variable.max} />
								<TextField label={t("panel.step")} inputmode="decimal" bind:value={variable.maxStep} />
							</div>
						{/if}
						<div class="line">
							<span aria-hidden="true">{t("panel.aiRead")}</span>
							<Switch
								label={t("panel.aiRead")}
								checked={variable.aiRead}
								onchange={on => {
									variable.aiRead = on;
									if (!on) variable.aiWrite = false;
								}}
							/>
						</div>
						<div class="line">
							<span aria-hidden="true">{t("panel.aiWrite")}</span>
							<Switch
								label={t("panel.aiWrite")}
								checked={variable.aiWrite}
								onchange={on => {
									variable.aiWrite = on;
									if (on) variable.aiRead = true;
								}}
							/>
						</div>
						{#if mode === "bridge" && variable.groupIndex !== null && variable.aiWrite && variable.updateMode === "regex_bridge"}
							<span class="tag">{t("panel.bridgeManaged")}</span>
						{/if}
					</div>
				{/each}
				{#if problem}<p role="alert" class="problem">{problem}</p>{/if}
				<div><Button onclick={addVariable}><Icon name="plus" small />{t("status.add")}</Button></div>
			</section>

			<section class="group">
				<h3>{t("panel.template")}</h3>
				<TextField label={t("panel.template")} bare rows={6} bind:value={template} />
				<p class="soft">{t("panel.templateSyntaxHelp")}</p>
				{#if preview}
					<div class="preview">
						<Frame html={preview.html} title={t("card.preview")} mode="status-panel" />
					</div>
					{#if preview.truncated}
						<p role="status" class="notice-warn">{t("panel.previewTruncated")}</p>
					{/if}
					{#if preview.diagnostics.length}
						<div class="callout" role="status">
							<h4>{t("panel.diagTitle", { count: String(preview.diagnostics.length) })}</h4>
							<ul>
								{#each preview.diagnostics as diag, i (i)}
									<li>{diagLabel(diag.code)}</li>
								{/each}
							</ul>
						</div>
					{/if}
				{/if}
			</section>

			<section class="group">
				<TextField label={t("regexBridge.sampleTitle")} rows={3} placeholder={t("regexBridge.samplePlaceholder")} bind:value={sampleText} />
				{#if sampleText.trim()}
					<div class="sample" role="status">
						{#if sampleResult && sampleResult.effects.length}
							<h4>{t("regexBridge.sampleCaptured")}</h4>
							<dl class="captured">
								{#each sampleResult.effects as effect (effect.key)}
									<div><dt>{effect.key}</dt><dd>{effect.valueJson}</dd></div>
								{/each}
							</dl>
							<h4>{t("regexBridge.sampleClean")}</h4>
							<pre>{sampleResult.cleanBody}</pre>
						{:else}
							<p class="soft">{t("regexBridge.sampleNone")}</p>
						{/if}
					</div>
				{/if}
			</section>

			<div class="actions">
				<Button onclick={onclose}>{t("common.cancel")}</Button>
				<Button look="primary" type="submit" disabled={!canSubmit}>{t("regexBridge.submit")}</Button>
			</div>
		</form>
	{/if}
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
	}
	.summary {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-end;
		justify-content: space-between;
		gap: var(--space-12);
	}
	.summary > :global(label) {
		flex: 1;
		min-width: var(--width-tile);
	}
	.badge,
	.tag {
		display: inline-flex;
		align-items: center;
		min-height: var(--height-pill);
		padding: 0 var(--space-10);
		border-radius: var(--radius-round);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
	.badge[data-eligibility="review_required"],
	.badge[data-eligibility="template_only"] {
		background-color: var(--color-yellow-soft);
		color: var(--color-yellow-text);
	}
	.badge[data-eligibility="unsupported"] {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.tag {
		align-self: flex-start;
		min-height: var(--height-badge);
		padding: var(--space-2) var(--space-8);
		border-radius: var(--radius-badge);
	}
	.soft {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.problem {
		color: var(--color-danger-text);
		font: var(--text-body);
	}
	.notice-warn {
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-yellow-soft);
		color: var(--color-yellow-text);
		font: var(--text-body);
	}
	.callout {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.callout h3,
	.callout h4,
	.group h3,
	.sample h4 {
		font: var(--text-section);
	}
	.callout ul {
		margin: 0;
		padding-left: var(--space-20);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.modes {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		min-width: 0;
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0 0 var(--space-6);
		color: var(--color-text-soft);
		font: var(--text-section);
	}
	.mode {
		display: flex;
		align-items: flex-start;
		gap: var(--space-10);
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		cursor: pointer;
	}
	.mode.disabled {
		opacity: var(--opacity-disabled);
		cursor: not-allowed;
	}
	.mode input {
		margin-top: var(--space-4);
		accent-color: var(--color-accent);
	}
	.mode-text {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.mode-text strong {
		font: var(--text-body-medium);
	}
	.mode-text small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.toggle-block,
	.group {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.variable {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	.top {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr)) auto;
		align-items: end;
		gap: var(--space-8);
	}
	.limits {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--space-8);
	}
	.kind {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	.kind span {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.kind :global(select) {
		width: 100%;
		background-color: var(--color-field);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-body);
	}
	.preview,
	.sample {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.captured {
		margin: 0;
	}
	.captured > div {
		display: flex;
		justify-content: space-between;
		gap: var(--space-8);
		min-height: var(--height-control-small);
		font: var(--text-body);
	}
	.captured dt {
		color: var(--color-text-soft);
	}
	.captured dd {
		margin: 0;
		font: var(--text-code);
	}
	.sample pre {
		margin: 0;
		font: var(--text-body);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
