<script lang="ts">
	import { _ } from "svelte-i18n";
	import { library } from "$/features/character/library.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button, Dialog, Field, Input, Segmented, Select, Switch, Textarea } from "$shared/ui";
	import {
		upsertRegexScript,
		type RegexPlacement,
		type RegexScope,
		type RegexScriptData,
		type RegexScriptInputData,
		type RegexTarget,
	} from "./storyPanelApi";

	interface Props {
		storyId?: string | null;
		storyTitle?: string;
		sortOrder?: number;
		onsaved?: (s: RegexScriptData) => void;
	}

	let { storyId = null, storyTitle = "", sortOrder = 0, onsaved }: Props = $props();

	const PLACE = $derived<Record<RegexPlacement, string>>({
		user_input: $_("settings.regexSec.placeUser"),
		ai_output: $_("settings.regexSec.placeAi"),
		world_info: $_("settings.regexSec.placeWi"),
	});
	const TARGET = $derived<Record<RegexTarget, string>>({
		stored: $_("settings.regexSec.targetStored"),
		prompt: $_("settings.regexSec.targetPrompt"),
		display: $_("settings.regexSec.targetDisplay"),
	});

	let open = $state(false);
	let draft = $state<(RegexScriptInputData & { target: RegexTarget }) | null>(null);

	function startNew(defaults: Partial<RegexScriptInputData> = {}) {
		draft = {
			id: null,
			name: "",
			findRegex: "",
			replaceString: "",
			trimStrings: [],
			placement: ["ai_output"],
			target: "display",
			scope: "global",
			scopeId: null,
			substituteMacros: "none",
			runOnEdit: true,
			minDepth: null,
			maxDepth: null,
			enabled: true,
			sortOrder,
			sourceFormat: "native",
			extraJson: null,
			...defaults,
		};
		open = true;
	}

	function startEdit(s: RegexScriptData) {
		draft = { ...s, placement: [...s.placement], trimStrings: [...s.trimStrings] };
		open = true;
	}

	function togglePlace(p: RegexPlacement) {
		if (!draft) return;
		draft.placement = draft.placement.includes(p)
			? draft.placement.filter((x) => x !== p)
			: [...draft.placement, p];
	}

	const plain = (d: RegexScriptInputData): RegexScriptInputData => JSON.parse(JSON.stringify(d));

	async function save() {
		if (!draft || !draft.name.trim() || !draft.findRegex.trim() || !draft.placement.length) return;
		const saved = await upsertRegexScript({ ...plain(draft), name: draft.name.trim() });
		open = false;
		toasts.success($_("settings.more3.savedToast"));
		onsaved?.(saved);
	}

	export { startNew, startEdit };

	const scopeOptions = $derived(
		draft?.scope === "character"
			? library.characters.map((c) => ({ value: c.id, label: c.name }))
			: draft?.scope === "story" && storyId
				? [{ value: storyId, label: storyTitle || $_("chatPanel.thisConvHeading") }]
				: [],
	);

	function setScope(scope: RegexScope) {
		if (!draft) return;
		draft.scope = scope;
		draft.scopeId =
			scope === "global"
				? null
				: scope === "character"
					? (library.characters[0]?.id ?? null)
					: (storyId ?? null);
	}
</script>

<Dialog
	bind:open
	title={draft?.id ? $_("settings.more3.regexEditTitle") : $_("settings.more3.regexNewTitle")}
	size="lg"
>
	{#if draft}
		<div class="form">
			<Field label={$_("settings.more3.name")} required>
				<Input bind:value={draft.name} placeholder={$_("settings.more3.regexNamePlaceholder")} />
			</Field>
			<Field label={$_("settings.more3.findPattern")} hint={$_("settings.more3.findPatternHint")} required>
				<Input bind:value={draft.findRegex} placeholder="/<think>[\s\S]*?<\/think>/g" spellcheck={false} class="mono" />
			</Field>
			<Field label={$_("settings.more3.replaceWith")} hint={$_("settings.more3.replaceWithHint")}>
				<Textarea bind:value={draft.replaceString} mono rows={2} autosize maxRows={8} spellcheck={false} />
			</Field>
			<div class="two">
				<Field label={$_("settings.more3.applyTo")}>
					<div class="chips">
						{#each Object.entries(PLACE) as [id, label] (id)}
							<button
								type="button"
								class="chip"
								class:on={draft.placement.includes(id as RegexPlacement)}
								aria-pressed={draft.placement.includes(id as RegexPlacement)}
								onclick={() => togglePlace(id as RegexPlacement)}
							>
								{label}
							</button>
						{/each}
					</div>
				</Field>
				<Field label={$_("settings.more3.replaceTarget")}>
					<Segmented
						label={$_("settings.more3.replaceTarget")}
						bind:value={draft.target}
						options={(Object.entries(TARGET) as [RegexTarget, string][]).map(([value, label]) => ({
							value,
							label,
						}))}
					/>
				</Field>
			</div>
			<div class="two">
				<Field label={$_("settings.more3.scopeLabel")}>
					<Segmented
						label={$_("settings.more3.scopeLabel")}
						value={draft.scope ?? "global"}
						options={[
							{ value: "global", label: $_("common.all") },
							{ value: "character", label: $_("settings.dataSec.counts.characters") },
							{ value: "story", label: $_("chatPanel.thisConvHeading") },
						]}
						onchange={setScope}
					/>
				</Field>
				{#if draft.scope !== "global"}
					<Field
						label={draft.scope === "character"
							? $_("settings.dataSec.counts.characters")
							: $_("chatPanel.thisConvHeading")}
					>
						<Select
							value={draft.scopeId ?? ""}
							options={scopeOptions}
							placeholder={$_("settings.chatSec.notSelected")}
							onchange={(e) => {
								if (draft) draft.scopeId = e.currentTarget.value;
							}}
						/>
					</Field>
				{/if}
			</div>
			<div class="two">
				<Field label={$_("settings.more3.macroSub")} hint={$_("settings.more3.macroSubHint")}>
					<Select
						bind:value={draft.substituteMacros}
						options={[
							{ value: "none", label: $_("settings.more3.macroNone") },
							{ value: "raw", label: $_("settings.more3.macroRaw") },
							{ value: "escaped", label: $_("settings.more3.macroEscaped") },
						]}
					/>
				</Field>
				<Field label={$_("settings.more3.depthLabel")} hint={$_("settings.more3.depthHint")}>
					<div class="depth">
						<Input type="number" min="0" placeholder={$_("settings.more3.depthMin")} bind:value={draft.minDepth} />
						<span>~</span>
						<Input type="number" min="0" placeholder={$_("settings.more3.depthMax")} bind:value={draft.maxDepth} />
					</div>
				</Field>
			</div>
			<Switch bind:checked={draft.runOnEdit} label={$_("settings.more3.runOnEdit")} />
		</div>
	{/if}
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>{$_("common.cancel")}</Button>
		<Button
			variant="primary"
			disabled={!draft?.name.trim() || !draft?.findRegex.trim() || !draft?.placement.length}
			onclick={() => void save()}
		>
			{$_("common.save")}
		</Button>
	{/snippet}
</Dialog>

<style>
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.two {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: var(--space-3);
	}
	.form :global(.mono input) {
		font-family: var(--font-mono);
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.chip {
		height: 28px;
		padding: 0 var(--space-3);
		border: 1px solid var(--border-strong);
		border-radius: 999px;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.chip.on {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--text);
	}
	.depth > :global(:not(span)) {
		flex: 1;
		min-width: 0;
	}
	.depth {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--text-faint);
	}
</style>
