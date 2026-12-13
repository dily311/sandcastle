<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, Copy, Download, Pencil, Plus, Trash2 } from "@lucide/svelte";
	import type {
		PromptBlocksInput_Deserialize as BlockInput,
		PromptPresetDetail_Serialize as Detail,
		PromptPresets_Serialize as Preset,
	} from "$/ipc/bindings";
	import { drops, extOf, storeFile } from "$/app/drop.svelte";
	import { Badge, Button, EmptyState, IconButton } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { JSON_FILES, pickFiles } from "$shared/ipc/dialog";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library } from "$/features/character/library.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import PresetEditor from "./PresetEditor.svelte";

	const src = { source: "preset" };
	let presets = $state<Preset[]>([]);
	let editing = $state<Detail | null>(null);
	let saving = $state(false);

	onMount(async () => {
		await Promise.all([appSetting.load(), reload()]);
	});

	async function reload() {
		presets = await call(commands.listPromptPresets(), src);
		void library.load().catch(() => {});
	}
	async function edit(p: Preset) {
		editing = await call(commands.getPromptPreset(p.id), src);
	}
	async function create() {
		const name = await promptText({ title: $_("settings.more.newPresetTitle"), input: { value: "", placeholder: $_("settings.more.presetNamePlaceholder") }, confirmLabel: $_("settings.more.createBtn") });
		if (!name?.trim()) return;
		const d = await call(
			commands.savePromptPreset(
				{ id: null, name: name.trim(), description: null, presetType: "chat_completion", sourceFormat: "native", configJson: {}, settingsJson: { temperature: 1, max_tokens: 1024, stream: true } },
				[
					block("main", $_("settings.more.blockMain"), "system", $_("settings.more.blockMainContent"), 0),
					block("charDescription", $_("settings.more.blockCharDesc"), "system", "", 1),
					block("personaDescription", $_("settings.more.blockPersonaDesc"), "system", "", 2),
					block("chatHistory", $_("settings.more.blockChatHistory"), "system", "", 3),
				],
			),
			src,
		);
		await reload();
		editing = d;
	}
	function block(identifier: string, name: string, role: string, content: string, sortOrder: number): BlockInput {
		return { id: null, presetId: "", name, identifier, blockType: "text", role, content, enabled: true, position: "relative", depth: 0, sortOrder, triggersJson: [], extraJson: null };
	}
	async function duplicate(p: Preset) {
		const d = await call(commands.getPromptPreset(p.id), src);
		await call(
			commands.savePromptPreset(
				{ ...d.preset, id: null, name: $_("settings.more.copySuffix", { values: { name: d.preset.name } }) },
				d.blocks.map((b) => ({ ...b, id: null })),
			),
			src,
		);
		await reload();
		toasts.success($_("settings.more.duplicatedToast"));
	}
	async function remove(p: Preset) {
		if (!(await confirmAction({ title: $_("settings.more.deletePresetTitle"), message: $_("settings.more.deletePresetMsg", { values: { name: p.name } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		await call(commands.deletePromptPreset(p.id), src);
		if (appSetting.value?.selectedPreset === p.id) await appSetting.update({ selectedPreset: "" });
		await reload();
	}
	async function importPaths(paths: string[]) {
		if (!paths.length) return;
		for (const path of paths) {
			const imported = await call(commands.importFilePath(path), src).catch(() => null);
			if (imported) toasts.success($_("settings.more.savedNamed", { values: { name: imported.name } }));
		}
		await reload();
	}
	async function importFiles() {
		const paths = await pickFiles([JSON_FILES], true);
		if (paths.length) await importPaths(paths);
	}
	$effect(() =>
		drops.register({
			label: $_("settings.more.dropPresetLabel"),
			hint: $_("settings.more.dropPresetHint"),
			accept: (f) => extOf(f) === "json",
			ondrop: async (files) => {
				const paths: string[] = [];
				for (const f of files) paths.push(await storeFile(f));
				await importPaths(paths);
			},
		}),
	);
	async function save(preset: Detail["preset"], blocks: BlockInput[]) {
		saving = true;
		try {
			const d = await call(commands.savePromptPreset({ ...preset, id: preset.id }, blocks), src);
			editing = null;
			await reload();
			toasts.success($_("settings.more.savedNamed", { values: { name: d.preset.name } }));
		} finally {
			saving = false;
		}
	}
	async function cancel() {
		if (await confirmAction({ title: $_("settings.more.stopEditTitle"), message: $_("settings.more.stopEditMsg"), confirmLabel: $_("settings.more.stopEditConfirm") })) editing = null;
	}
	const isDefault = (p: Preset) => appSetting.value?.selectedPreset === p.id;
</script>

{#if editing}
	{#key editing.preset.id}
		<div class="back">
			<IconButton label={$_("settings.more.backToPresetsAria")} size="sm" onclick={cancel}><ChevronLeft /></IconButton>
			<span>{$_("settings.more.presetLabel")}</span>
		</div>
		<Section title={editing.preset.name} lead={editing.preset.sourceFormat === "sillytavern" ? $_("settings.presetSec.importedSt") : undefined}>
			<PresetEditor detail={editing} {saving} onsave={save} oncancel={cancel} />
		</Section>
	{/key}
{:else}
	<Section title={$_("settings.presetSec.title")} lead={$_("settings.presetSec.lead")}>
		{#snippet actions()}
			<Button size="sm" onclick={() => void importFiles()}>{#snippet icon()}<Download />{/snippet}{$_("common.import")}</Button>
			<Button size="sm" variant="primary" onclick={create}>{#snippet icon()}<Plus />{/snippet}{$_("settings.presetSec.new")}</Button>
		{/snippet}
		{#if presets.length}
			<Group>
				{#each presets as p (p.id)}
					<Row label={p.name} desc={p.description || (p.sourceFormat === "sillytavern" ? $_("settings.presetSec.importedSt") : $_("settings.presetSec.noDesc"))}>
						{#if isDefault(p)}
							<Badge tone="accent">{$_("common.default")}</Badge>
						{:else}
							<Button size="sm" variant="ghost" onclick={() => appSetting.update({ selectedPreset: p.id })}>{$_("settings.presetSec.setDefault")}</Button>
						{/if}
						<IconButton label={$_("common.edit")} size="sm" onclick={() => edit(p)}><Pencil /></IconButton>
						<IconButton label={$_("common.duplicate")} size="sm" onclick={() => duplicate(p)}><Copy /></IconButton>
						<IconButton label={$_("common.delete")} size="sm" variant="danger" onclick={() => remove(p)}><Trash2 /></IconButton>
					</Row>
				{/each}
			</Group>
		{:else}
			<Group flush>
				<EmptyState title={$_("settings.presetSec.emptyTitle")} description={$_("settings.presetSec.emptyDesc")}></EmptyState>
			</Group>
		{/if}
	</Section>
{/if}

<style>
	.back {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin: calc(var(--space-4) * -1) 0 var(--space-2) calc(var(--space-2) * -1);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
