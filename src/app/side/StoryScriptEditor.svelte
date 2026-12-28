<script lang="ts">
	import { untrack } from "svelte";
	import type {
		ScriptHook,
		ScriptLanguage,
		ScriptValue,
		StoryScriptData,
		UserScriptExecutionV1_Serialize as Execution,
		UserScriptItemV1_Serialize as ScriptItem,
	} from "$/lib/bindings";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { useApp } from "../state.svelte";

	const ALL_HOOKS: ScriptHook[] = [
		"manual",
		"story_created",
		"before_send",
		"before_generate",
		"after_reply",
		"clock_changed",
		"day_changed",
		"place_changed",
		"variables_changed",
	];

	let {
		storyId,
		item,
		sortOrder,
		onsave,
		onclose,
	}: {
		storyId: string;
		item: ScriptItem | null;
		sortOrder: number;
		onsave: () => Promise<void>;
		onclose: () => void;
	} = $props();

	const app = useApp();
	const parseList = (raw: string) =>
		[...new Set(raw.split(",").map(s => s.trim()).filter(Boolean))];
	const newUuid = () =>
		typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
			? crypto.randomUUID()
			: "00000000-0000-4000-8000-" + Math.random().toString(16).slice(2, 14).padEnd(12, "0");

	const initial = untrack(() => item);
	let name = $state(initial?.name ?? "");
	let enabled = $state(initial?.enabled ?? true);
	let language = $state<ScriptLanguage>(initial?.data.language ?? "stscript");
	let hooks = $state<ScriptHook[]>(initial?.data.hooks.length ? [...initial.data.hooks] : ["day_changed"]);
	let channelsText = $state(initial?.data.channels.join(", ") ?? "scene");
	let readVarsText = $state(initial?.data.permissions.readVars.join(", ") ?? "체력");
	let writeVarsText = $state(initial?.data.permissions.writeVars.join(", ") ?? "체력");
	let watchVarsText = $state(initial?.data.watchVars.join(", ") ?? "");
	let injectPrompt = $state(initial?.data.permissions.injectPrompt ?? false);
	let emitNotice = $state(initial?.data.permissions.emitNotice ?? true);
	let emitNarrate = $state(initial?.data.permissions.emitNarrate ?? false);
	let suggestDraft = $state(initial?.data.permissions.suggestDraft ?? false);
	let blockSend = $state(initial?.data.permissions.blockSend ?? false);
	let code = $state(initial?.data.code ?? "");
	const logicalId = initial?.data.logicalId ?? newUuid();

	let testHook = $state<ScriptHook>(initial?.data.hooks[0] ?? "day_changed");
	let testVarsText = $state("");
	let testPlace = $state("");
	let testReply = $state("");
	let testVarsError = $state("");
	let testResult = $state.raw<Execution | null>(null);
	let testing = $state(false);
	let saving = $state(false);

	const channels = $derived(parseList(channelsText));
	const readVars = $derived(parseList(readVarsText));
	const writeVars = $derived(parseList(writeVarsText));
	const watchVars = $derived(parseList(watchVarsText));
	const hasNoticeChannel = $derived(channels.some(ch => ch.startsWith("notice:")));
	const invalidWatch = $derived(
		!readVars.includes("*") && watchVars.some(key => !readVars.includes(key)),
	);
	const canSave = $derived(
		Boolean(name.trim()) &&
			hooks.length > 0 &&
			channels.length > 0 &&
			!hasNoticeChannel &&
			!invalidWatch &&
			!saving,
	);

	function buildData(): StoryScriptData {
		return {
			schemaVersion: 1,
			logicalId,
			language,
			hooks: [...hooks],
			channels,
			watchVars,
			permissions: {
				readVars,
				writeVars,
				injectPrompt,
				emitNotice,
				emitNarrate,
				suggestDraft,
				blockSend,
			},
			code,
		};
	}

	function toggleHook(hook: ScriptHook) {
		if (hooks.includes(hook)) {
			hooks = hooks.filter(h => h !== hook);
		} else {
			hooks = [...hooks, hook];
		}
		if (hooks.length && !hooks.includes(testHook)) testHook = hooks[0];
	}

	async function runTest() {
		testVarsError = "";
		let vars: Record<string, ScriptValue> | null = null;
		if (testVarsText.trim()) {
			try {
				const parsed: unknown = JSON.parse(testVarsText);
				if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
					testVarsError = t("storyScripts.testVarsError");
					return;
				}
				vars = parsed as Record<string, ScriptValue>;
			} catch {
				testVarsError = t("storyScripts.testVarsError");
				return;
			}
		}
		testing = true;
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			testResult = await app.commands.userScriptTestRunV1({
				storyId,
				hook: testHook,
				channel: channels[0] && !channels[0].includes("*") ? channels[0] : "scene",
				scriptId: initial?.id ?? null,
				data: buildData(),
				vars,
				place: testPlace.trim() || null,
				replyText: testReply.trim() || null,
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			testing = false;
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!canSave) return;
		saving = true;
		try {
			const { expectedVisibilityEpoch, expectedRestoreGeneration } = app.fence();
			await app.commands.userScriptUpsertV1({
				storyId,
				scriptId: initial?.id ?? null,
				name: name.trim(),
				enabled,
				sortOrder: initial?.sortOrder ?? sortOrder,
				data: buildData(),
				expectedVisibilityEpoch,
				expectedRestoreGeneration,
			});
			await onsave();
			onclose();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			saving = false;
		}
	}
</script>

<Dialog title={initial ? t("storyScripts.editTitle") : t("storyScripts.newTitle")} {onclose}>
	<form class="editor" onsubmit={save}>
		<TextField label={t("storyScripts.name")} bind:value={name} />
		<div class="row">
			<label class="field">
				<span>{t("storyScripts.language")}</span>
				<select class="sc-edge sc-field" bind:value={language}>
					<option value="stscript">STscript</option>
					<option value="javascript">JavaScript</option>
				</select>
			</label>
			<div class="toggle">
				<Switch label={t("storyScripts.enabled")} checked={enabled} onchange={on => (enabled = on)} />
			</div>
		</div>

		<fieldset class="group">
			<legend>{t("storyScripts.hooks")}</legend>
			<div class="checks">
				{#each ALL_HOOKS as hook (hook)}
					<label class="check">
						<input type="checkbox" checked={hooks.includes(hook)} onchange={() => toggleHook(hook)} />
						<span>{t(`storyScripts.hook.${hook}` as TextKey)}</span>
					</label>
				{/each}
			</div>
		</fieldset>

		<TextField label={t("storyScripts.channels")} bind:value={channelsText} />
		{#if hasNoticeChannel}<p class="error" role="alert">{t("storyScripts.channelError")}</p>{/if}

		<TextField label={t("storyScripts.readVars")} bind:value={readVarsText} />
		<TextField label={t("storyScripts.writeVars")} bind:value={writeVarsText} />
		<TextField label={t("storyScripts.watchVars")} bind:value={watchVarsText} />
		{#if invalidWatch}<p class="error" role="alert">{t("storyScripts.watchError")}</p>{/if}

		<fieldset class="group">
			<legend>{t("storyScripts.permissions")}</legend>
			<div class="checks">
				<label class="check"><input type="checkbox" bind:checked={injectPrompt} /><span>{t("storyScripts.perm.injectPrompt")}</span></label>
				<label class="check"><input type="checkbox" bind:checked={emitNotice} /><span>{t("storyScripts.perm.emitNotice")}</span></label>
				<label class="check"><input type="checkbox" bind:checked={emitNarrate} /><span>{t("storyScripts.perm.emitNarrate")}</span></label>
				<label class="check"><input type="checkbox" bind:checked={suggestDraft} /><span>{t("storyScripts.perm.suggestDraft")}</span></label>
				<label class="check"><input type="checkbox" bind:checked={blockSend} /><span>{t("storyScripts.perm.blockSend")}</span></label>
			</div>
		</fieldset>

		<label class="field">
			<span>{t("storyScripts.code")}</span>
			<textarea
				class="sc-edge sc-field code"
				spellcheck="false"
				autocomplete="off"
				rows="7"
				bind:value={code}
				placeholder={language === "javascript"
					? 'function run(ctx) {\n  const hp = Number(ctx.vars.get("체력") ?? 0);\n  return [{ type: "set", key: "체력", value: Math.min(100, hp + 40) }];\n}'
					: "/getvar 체력 | /add {{pipe}} 40 | /min {{pipe}} 100 | /setvar key=체력 {{pipe}}"}
			></textarea>
		</label>

		<section class="testbox">
			<div class="testhead">
				<strong>{t("storyScripts.testSection")}</strong>
				<Button onclick={() => void runTest()} disabled={testing || hasNoticeChannel || invalidWatch}>
					{t("storyScripts.testRun")}
				</Button>
			</div>
			<div class="row">
				<label class="field">
					<span>{t("storyScripts.testHook")}</span>
					<select class="sc-edge sc-field" bind:value={testHook}>
						{#each ALL_HOOKS as hook (hook)}
							<option value={hook}>{t(`storyScripts.hook.${hook}` as TextKey)}</option>
						{/each}
					</select>
				</label>
				<TextField label={t("storyScripts.testPlace")} bind:value={testPlace} />
			</div>
			<TextField label={t("storyScripts.testVars")} bind:value={testVarsText} placeholder={'{"체력": 40}'} />
			{#if testVarsError}<p class="error" role="alert">{testVarsError}</p>{/if}
			{#if testHook === "after_reply"}
				<TextField label={t("storyScripts.testReply")} bind:value={testReply} />
			{/if}
			{#if testResult}
				<div class="preview" data-testid="script-test-preview">
					{#each testResult.results as res, i (`${res.scriptId}:${i}`)}
						<div class="line">
							<span class="badge">{res.status}</span>
							<span>{res.durationMs}ms</span>
							{#if res.reason}<span class="muted">{res.reason}</span>{/if}
						</div>
					{/each}
					<div class="sub">
						<strong>{t("storyScripts.testVarsDiff")}</strong>
						{#if testResult.variables.length}
							{#each testResult.variables as diff (diff.key)}
								<div class="line">
									<code>{diff.key}</code>: {JSON.stringify(diff.before)} → {JSON.stringify(diff.after)}
								</div>
							{/each}
						{:else}
							<span class="muted">{t("storyScripts.testNoChanges")}</span>
						{/if}
					</div>
					{#if testResult.promptPreview}
						<div class="sub">
							<strong>{t("storyScripts.testPrompt")}</strong> ({testResult.promptBytes}B / ~{testResult.estimatedTokens}t)
							<pre>{testResult.promptPreview}</pre>
						</div>
					{/if}
				</div>
			{/if}
		</section>

		<div class="actions">
			<Button onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={!canSave}>{t("common.save")}</Button>
		</div>
	</form>
</Dialog>

<style>
	.editor {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
	}
	.row {
		display: flex;
		gap: var(--space-8);
		align-items: flex-end;
	}
	.row > .field {
		flex: 1;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	select,
	.code {
		width: 100%;
		padding: var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
		font: var(--text-body);
	}
	.code {
		font: var(--text-code);
		resize: vertical;
	}
	.group {
		margin: 0;
		padding: var(--space-8);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-control);
	}
	legend {
		padding: 0 var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.checks {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.check {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		color: var(--color-text);
		font: var(--text-caption);
		cursor: pointer;
	}
	.error {
		margin: 0;
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	.testbox {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-10);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.testhead {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		font: var(--text-caption);
	}
	.preview {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		font: var(--text-caption);
	}
	.line {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
	}
	.sub {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.badge {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-control);
		background-color: var(--color-accent-soft);
		color: var(--color-text);
		font: var(--text-caption);
		font-weight: var(--weight-strong);
	}
	.muted {
		color: var(--color-text-soft);
	}
	pre {
		margin: 0;
		padding: var(--space-8);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		font: var(--text-code);
		white-space: pre-wrap;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
