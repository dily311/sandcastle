<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowLeft, Bot, Ellipsis, Eye, EyeOff, Pencil, Plus, Trash2, Upload, X } from "@lucide/svelte";
	import { Badge, Button, ContextMenu, EmptyState, IconButton, Input, ItemCard, Select, Switch, Textarea, type MenuItem } from "$shared/ui";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { call, commands } from "$shared/ipc/client";
	import { onEvent } from "$shared/ipc/events";
	import { nav } from "$app/nav.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { library } from "$features/character/library.svelte";
	import ModelPicker from "./ModelPicker.svelte";
	import { chatApiOptions, orNull } from "./pluginSettingForm.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import type {
		MascotBehaviorWeights_Serialize,
		MascotCharacterConfig_Serialize,
		WidgetMascotSetting_Serialize,
	} from "$ipc/bindings";
	import {
		createMascotConfig,
		defaultWidgetMascotSetting,
		MASCOT_DIALOGUE_FIELDS,
		MASCOT_IMAGE_SLOTS,
		type MascotDialogueKey,
		type MascotImageSlot,
	} from "$lib/features/impl/widget/mascot/simejiType";

	let { editId = null }: { editId?: string | null } = $props();
	const src = { source: "widget.mascot" };

	let setting = $state<WidgetMascotSetting_Serialize>(defaultWidgetMascotSetting());
	let ready = $state(false);
	let uploadingSlot = $state<MascotImageSlot | null>(null);
	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; label: string } | null>(null);

	const selected = $derived(editId ? (setting.characters.find((c) => c.id === editId) ?? null) : null);
	const characterOptions = $derived([
		{ value: "", label: $_("settings.mascot.unlinked") },
		...library.characters.map((c) => ({ value: c.id, label: c.name })),
	]);
	const personaOptions = $derived([
		{ value: "", label: $_("settings.mascot.appDefaultPersona") },
		...library.personas.map((p) => ({ value: p.id, label: p.name })),
	]);
	const presetOptions = $derived([
		{ value: "", label: $_("settings.mascot.appDefaultPreset") },
		...library.presets.map((p) => ({ value: p.id, label: p.name })),
	]);

	const WEIGHT_ITEMS = $derived<{ key: keyof MascotBehaviorWeights_Serialize; label: string }[]>([
		{ key: "idle", label: $_("settings.mascot.wIdle") },
		{ key: "walk", label: $_("settings.mascot.wWalk") },
		{ key: "sitting", label: $_("settings.mascot.wSitting") },
		{ key: "sleep", label: $_("settings.mascot.wSleep") },
		{ key: "working", label: $_("settings.mascot.wWorking") },
	]);

	const totalWeight = $derived.by(() => {
		if (!selected) return 1;
		const w = selected.behaviorWeights;
		return Math.max(1, w.idle + w.walk + w.sitting + w.sleep + w.working);
	});

	onMount(() => {
		let unlisten: (() => void) | undefined;
		void (async () => {
			if (!library.loaded) await library.load().catch(() => {});
			const loaded = await call(commands.getWidgetMascotSettings(), { ...src, silent: true }).catch(() =>
				defaultWidgetMascotSetting(),
			);
			setting = loaded;
			ready = true;
			unlisten = await onEvent<WidgetMascotSetting_Serialize>("widget_mascot::changed", (next) => {
				setting = next;
			});
		})();
		return () => unlisten?.();
	});

	async function persist(next: WidgetMascotSetting_Serialize) {
		setting = next;
		await call(commands.saveWidgetMascotSettings(next), src).catch(() => {});
	}

	function patchGlobal(patch: Partial<WidgetMascotSetting_Serialize>) {
		void persist({ ...setting, ...patch });
	}

	function patchCharacter(id: string, patch: Partial<MascotCharacterConfig_Serialize>) {
		const next: WidgetMascotSetting_Serialize = {
			...setting,
			characters: setting.characters.map((c) => (c.id === id ? { ...c, ...patch } : c)),
		};
		void persist(next);
	}

	async function addMascot() {
		const idx = setting.characters.length + 1;
		const created = createMascotConfig({ name: $_("settings.mascot.defaultName", { values: { idx } }) });
		const next: WidgetMascotSetting_Serialize = {
			...setting,
			characters: [...setting.characters, created],
		};
		await persist(next);
	}

	async function removeMascot(id: string, goBack = false) {
		const target = setting.characters.find((c) => c.id === id);
		if (!target) return;
		if (
			!(await confirmAction({
				title: $_("settings.mascot.deleteTitle"),
				message: $_("settings.mascot.deleteMsg", { values: { name: target.name } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		)
			return;
		const remaining = setting.characters.filter((c) => c.id !== id);
		await persist({ ...setting, characters: remaining });
		const allPaths = Object.values(target.images).flat();
		for (const p of allPaths) {
			void commands.deleteWidgetMascotImage(p).catch(() => {});
		}
		toasts.info($_("settings.mascot.deletedToast", { values: { name: target.name } }));
		if (goBack) void nav.go({ page: "settings", tab: "widget", edit: "shimeji" });
	}

	function openDetail(id: string) {
		void nav.go({ page: "settings", tab: "widget", edit: `shimeji:${id}` });
	}

	function onLinkCharacter(id: string, charIdRaw: string) {
		const characterId = orNull(charIdRaw);
		const cur = setting.characters.find((c) => c.id === id);
		if (!cur) return;
		const linked = characterId ? library.characters.find((c) => c.id === characterId) : null;
		const shouldRename = linked && (!cur.name.trim() || /^시메지\s*\d*$|^새 시메지$|^shimeji\s*\d*$|^new shimeji$/i.test(cur.name.trim())); // i18n-ignore: 기본 시메지 이름 패턴 매칭
		patchCharacter(id, {
			characterId,
			...(shouldRename ? { name: linked.name } : {}),
		});
	}

	async function uploadImages(mascotId: string, slot: MascotImageSlot) {
		const files = await pickFiles([IMAGE_FILES], true);
		if (!files.length) return;
		uploadingSlot = slot;
		try {
			const uploaded: string[] = [];
			for (const filePath of files) {
				const savedPath = await call(commands.uploadWidgetMascotImage(mascotId, slot, filePath), src);
				if (savedPath) uploaded.push(savedPath);
			}
			const cur = setting.characters.find((c) => c.id === mascotId);
			if (!cur || !uploaded.length) return;
			patchCharacter(mascotId, {
				images: {
					...cur.images,
					[slot]: [...cur.images[slot], ...uploaded],
				},
			});
		} finally {
			uploadingSlot = null;
		}
	}

	async function removeImage(mascotId: string, slot: MascotImageSlot, index: number) {
		const cur = setting.characters.find((c) => c.id === mascotId);
		if (!cur) return;
		const targetPath = cur.images[slot][index];
		const nextList = cur.images[slot].filter((_, i) => i !== index);
		patchCharacter(mascotId, {
			images: { ...cur.images, [slot]: nextList },
		});
		if (targetPath) {
			void commands.deleteWidgetMascotImage(targetPath).catch(() => {});
		}
	}

	function updateWeight(mascotId: string, key: keyof MascotBehaviorWeights_Serialize, value: number) {
		const cur = setting.characters.find((c) => c.id === mascotId);
		if (!cur) return;
		patchCharacter(mascotId, {
			behaviorWeights: { ...cur.behaviorWeights, [key]: Math.max(0, Math.min(100, Math.round(value))) },
		});
	}

	function updateDialogue(mascotId: string, key: MascotDialogueKey, rawText: string) {
		const cur = setting.characters.find((c) => c.id === mascotId);
		if (!cur) return;
		const lines = rawText
			.split(/\r?\n/)
			.map((l) => l.trim())
			.filter(Boolean);
		patchCharacter(mascotId, {
			dialogues: { ...cur.dialogues, [key]: lines },
		});
	}

	function previewOf(c: MascotCharacterConfig_Serialize): string | null {
		const first = c.images.idle[0] ?? Object.values(c.images).flat()[0];
		if (first) return fileSrc(first);
		const linked = c.characterId ? library.characters.find((ch) => ch.id === c.characterId) : null;
		return linked?.avatar ? fileSrc(linked.avatar) : null;
	}

	function linkedNameOf(c: MascotCharacterConfig_Serialize): string {
		if (!c.characterId) return $_("settings.mascot.unlinked");
		return library.characters.find((ch) => ch.id === c.characterId)?.name ?? $_("settings.mascot.unlinked");
	}

	function openCardMenu(e: MouseEvent, c: MascotCharacterConfig_Serialize, fromButton = false) {
		e.preventDefault();
		const at = fromButton
			? (() => {
					const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
					return { x: r.right, y: r.bottom + 4, align: "end" as const };
				})()
			: { x: e.clientX, y: e.clientY };
		menu = {
			at,
			label: $_("settings.mascot.cardMenuAria", { values: { name: c.name } }),
			items: [
				{ label: $_("common.edit"), icon: Pencil, onselect: () => openDetail(c.id) },
				{
					label: c.enabled ? $_("settings.mascot.hideMenu") : $_("settings.mascot.showMenu"),
					icon: c.enabled ? EyeOff : Eye,
					onselect: () => patchCharacter(c.id, { enabled: !c.enabled }),
				},
				{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void removeMascot(c.id) },
			],
		};
	}
</script>

{#if !editId}
	<Section title={$_("settings.widgetSec.tabShimeji")} lead={$_("settings.mascot.manageLead")}>
		{#snippet actions()}
			<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "widget" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
			<Button size="sm" variant="primary" onclick={addMascot}>{#snippet icon()}<Plus />{/snippet}{$_("settings.mascot.addBtn")}</Button>
		{/snippet}

		{#if ready}
			<Group title={$_("settings.mascot.pairChatGroup")}>
				<Row label={$_("settings.mascot.pairChatEnable")} desc={$_("settings.mascot.pairChatEnableDesc")} nowrap>
					<Switch
						checked={setting.pairChatEnabled}
						label={$_("settings.mascot.pairChatEnable")}
						hideLabel
						onchange={(v) => patchGlobal({ pairChatEnabled: v })}
					/>
				</Row>
				{#if setting.pairChatEnabled}
					<Row label={$_("settings.mascot.pairChatAi")} desc={$_("settings.mascot.pairChatAiDesc")} nowrap>
						<Switch
							checked={setting.pairChatUseAi}
							label={$_("settings.mascot.pairChatAi")}
							hideLabel
							onchange={(v) => patchGlobal({ pairChatUseAi: v })}
						/>
					</Row>
					<Row label={$_("settings.mascot.pairChatInterval")} desc={$_("settings.mascot.pairChatIntervalDesc", { values: { sec: setting.pairChatIntervalSec } })}>
						<div class="range-inline">
							<input
								type="range"
								min="20"
								max="600"
								step="10"
								value={setting.pairChatIntervalSec}
								aria-label={$_("settings.mascot.pairChatIntervalAria")}
								onchange={(e) => patchGlobal({ pairChatIntervalSec: Number(e.currentTarget.value) })}
							/>
							<span class="num">{$_("settings.mascot.secUnit", { values: { sec: setting.pairChatIntervalSec } })}</span>
						</div>
					</Row>
				{/if}
			</Group>

			<div class="list-head">
				<h3>{$_("settings.mascot.listGroup")} ({setting.characters.length})</h3>
			</div>
			{#if setting.characters.length}
				<div class="mgrid">
					{#each setting.characters as c (c.id)}
						<ItemCard
							ratio="1 / 1"
							title={c.name}
							desc={linkedNameOf(c)}
							image={previewOf(c)}
							onclick={() => openDetail(c.id)}
							oncontextmenu={(e) => openCardMenu(e, c)}
						>
							{#snippet fallback()}<Bot />{/snippet}
							{#snippet badges()}
								<Badge tone={c.enabled ? "accent" : "neutral"}>
									{c.enabled ? $_("settings.mascot.activeBadge") : $_("settings.mascot.hiddenBadge")}
								</Badge>
								{#if c.useAiDialogue}
									<Badge>{$_("settings.mascot.aiBadge")}</Badge>
								{/if}
							{/snippet}
							{#snippet menu()}
								<IconButton
									size="sm"
									label={$_("settings.mascot.cardMenuAria", { values: { name: c.name } })}
									onclick={(e) => openCardMenu(e, c, true)}
								>
									<Ellipsis />
								</IconButton>
							{/snippet}
						</ItemCard>
					{/each}
				</div>
			{:else}
				<Group flush>
					<EmptyState title={$_("settings.widgetSec.tabShimeji")} description={$_("settings.mascot.emptyDesc")}>
						{#snippet action()}<Button size="sm" variant="primary" onclick={addMascot}>{#snippet icon()}<Plus />{/snippet}{$_("settings.mascot.createFirstBtn")}</Button>{/snippet}
					</EmptyState>
				</Group>
			{/if}
		{/if}
	</Section>
{:else}
	<Section title={selected?.name ?? $_("settings.widgetSec.tabShimeji")} lead={$_("settings.mascot.detailLead")}>
		{#snippet actions()}
			<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "widget", edit: "shimeji" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
			{#if selected}
				<Button size="sm" variant="danger" onclick={() => void removeMascot(selected.id, true)}>{#snippet icon()}<Trash2 />{/snippet}{$_("common.delete")}</Button>
			{/if}
		{/snippet}

		{#if ready}
			{#if selected}
				<Group title={$_("settings.mascot.basicGroup")}>
					<Row label={$_("settings.mascot.displayName")}>
						<Input
							value={selected.name}
							maxlength={40}
							aria-label={$_("settings.mascot.nameAria")}
							onchange={(e) => patchCharacter(selected.id, { name: e.currentTarget.value.trim() || $_("settings.mascot.fallbackName") })}
						/>
					</Row>
					<Row label={$_("settings.mascot.showOnScreen")} nowrap>
						<Switch
							checked={selected.enabled}
							label={$_("settings.mascot.showOnScreen")}
							hideLabel
							onchange={(v) => patchCharacter(selected.id, { enabled: v })}
						/>
					</Row>
					<Row label={$_("settings.mascot.linkedChar")} desc={$_("settings.mascot.linkedCharDesc")}>
						<Select
							value={selected.characterId ?? ""}
							options={characterOptions}
							aria-label={$_("settings.mascot.linkedChar")}
							onchange={(e) => onLinkCharacter(selected.id, e.currentTarget.value)}
						/>
					</Row>
					<Row label={$_("settings.mascot.linkedPersona")} desc={$_("settings.mascot.linkedPersonaDesc")}>
						<Select
							value={selected.personaId ?? ""}
							options={personaOptions}
							aria-label={$_("settings.mascot.linkedPersona")}
							onchange={(e) => patchCharacter(selected.id, { personaId: orNull(e.currentTarget.value) })}
						/>
					</Row>
					<Row label={$_("settings.mascot.linkedApi")} desc={$_("settings.mascot.linkedApiDesc")}>
						<Select
							value={selected.apiProfileId ?? ""}
							options={chatApiOptions($_("settings.mascot.appDefaultApi"))}
							aria-label={$_("settings.mascot.linkedApi")}
							onchange={(e) => patchCharacter(selected.id, { apiProfileId: orNull(e.currentTarget.value), model: null })}
						/>
					</Row>
					{#if selected.apiProfileId}
						<Row label={$_("settings.mascot.linkedModel")} desc={$_("settings.mascot.linkedModelDesc")}>
							<ModelPicker
								profile={library.apis.find((a) => a.id === selected.apiProfileId)}
								value={selected.model || null}
								onchange={(m) => patchCharacter(selected.id, { model: m ?? null })}
								label={$_("settings.mascot.modelAria")}
							/>
						</Row>
					{/if}
					<Row label={$_("settings.mascot.linkedPreset")} desc={$_("settings.mascot.linkedPresetDesc")}>
						<Select
							value={selected.presetId ?? ""}
							options={presetOptions}
							aria-label={$_("settings.mascot.linkedPreset")}
							onchange={(e) => patchCharacter(selected.id, { presetId: orNull(e.currentTarget.value) })}
						/>
					</Row>
					<Row label={$_("settings.mascot.useAiDialogue")} desc={$_("settings.mascot.useAiDialogueDesc")} nowrap>
						<Switch
							checked={selected.useAiDialogue}
							label={$_("settings.mascot.useAiDialogue")}
							hideLabel
							onchange={(v) => patchCharacter(selected.id, { useAiDialogue: v })}
						/>
					</Row>
					<Row label={$_("settings.mascot.scale")} desc="{Math.round((selected.scale ?? 1) * 100)}%">
						<div class="range-inline">
							<input
								type="range"
								min="0.5"
								max="2.0"
								step="0.1"
								value={selected.scale}
								aria-label={$_("settings.mascot.scaleAria")}
								onchange={(e) => patchCharacter(selected.id, { scale: Number(e.currentTarget.value) })}
							/>
							<span class="num">{(selected.scale ?? 1).toFixed(1)}x</span>
						</div>
					</Row>
					<Row label={$_("settings.mascot.speed")} desc={$_("settings.mascot.speedDesc")}>
						<div class="range-inline">
							<input
								type="range"
								min="30"
								max="200"
								step="10"
								value={selected.speed}
								aria-label={$_("settings.mascot.speedAria")}
								onchange={(e) => patchCharacter(selected.id, { speed: Number(e.currentTarget.value) })}
							/>
							<span class="num">{Math.round(selected.speed ?? 80)}</span>
						</div>
					</Row>
				</Group>

				<Group title={$_("settings.mascot.imagesGroup")}>
					<p class="group-desc">{$_("settings.mascot.imagesGroupDesc")}</p>
					<div class="slot-grid">
						{#each MASCOT_IMAGE_SLOTS as slot (slot.key)}
							{@const imgs = selected.images[slot.key] ?? []}
							{@const slabel = $_(`widgetExtra.imageSlots.${slot.key}.label`, { default: slot.label })}
							{@const shint = $_(`widgetExtra.imageSlots.${slot.key}.hint`, { default: slot.hint })}
							<div class="slot-card">
								<div class="slot-head">
									<div>
										<div class="slot-title">{slabel}</div>
										<div class="slot-hint">{shint}</div>
									</div>
									<Button
										size="sm"
										variant="ghost"
										disabled={uploadingSlot === slot.key}
										onclick={() => void uploadImages(selected.id, slot.key)}
									>
										<Upload size={13} /> {$_("settings.mascot.uploadBtn")}
									</Button>
								</div>
								{#if imgs.length > 0}
									<div class="thumb-list">
										{#each imgs as imgPath, idx (imgPath + idx)}
											<div class="thumb-item">
												<img src={fileSrc(imgPath) ?? ""} alt="{slabel} {idx + 1}" />
												<button
													type="button"
													class="thumb-del"
													aria-label={$_("settings.mascot.deleteImgAria")}
													onclick={() => void removeImage(selected.id, slot.key, idx)}
												>
													<X size={11} />
												</button>
											</div>
										{/each}
									</div>
								{:else}
									<div class="slot-empty">{$_("settings.mascot.noImages")}</div>
								{/if}
							</div>
						{/each}
					</div>
				</Group>

				<Group title={$_("settings.mascot.behaviorGroup")}>
					<p class="group-desc">{$_("settings.mascot.behaviorGroupDesc")}</p>
					<Row label={$_("settings.mascot.actionInterval")} desc={$_("settings.mascot.actionIntervalDesc", { values: { sec: selected.actionIntervalSec } })}>
						<div class="range-inline">
							<input
								type="range"
								min="2"
								max="30"
								step="1"
								value={selected.actionIntervalSec}
								aria-label={$_("settings.mascot.actionInterval")}
								onchange={(e) => patchCharacter(selected.id, { actionIntervalSec: Number(e.currentTarget.value) })}
							/>
							<span class="num">{$_("settings.mascot.secUnit", { values: { sec: selected.actionIntervalSec } })}</span>
						</div>
					</Row>
					{#each WEIGHT_ITEMS as item (item.key)}
						{@const val = selected.behaviorWeights[item.key]}
						{@const pct = Math.round((val / totalWeight) * 100)}
						<Row label={item.label} desc={$_("settings.mascot.weightPct", { values: { pct } })}>
							<div class="range-inline">
								<input
									type="range"
									min="0"
									max="100"
									step="5"
									value={val}
									aria-label={$_("settings.mascot.weightAria", { values: { label: item.label } })}
									onchange={(e) => updateWeight(selected.id, item.key, Number(e.currentTarget.value))}
								/>
								<span class="num">{val}</span>
							</div>
						</Row>
					{/each}
				</Group>

				<Group title={$_("settings.mascot.dialogueGroup")}>
					<p class="group-desc">{$_("settings.mascot.dialogueGroupDesc")}</p>
					<div class="dialogue-list">
						{#each MASCOT_DIALOGUE_FIELDS as field (field.key)}
							{@const flabel = $_(`widgetExtra.dialogueFields.${field.key}.label`, { default: field.label })}
							{@const fhint = $_(`widgetExtra.dialogueFields.${field.key}.hint`, { default: field.hint })}
							<label class="dialogue-field">
								<div class="dialogue-head">
									<span class="dialogue-label">{flabel}</span>
									<span class="dialogue-hint">{fhint}</span>
								</div>
								<Textarea
									value={(selected.dialogues[field.key] ?? []).join("\n")}
									rows={2}
									autosize
									maxRows={6}
									placeholder={$_("settings.mascot.dialoguePlaceholder")}
									aria-label={flabel}
									onchange={(e) => updateDialogue(selected.id, field.key, e.currentTarget.value)}
								/>
							</label>
						{/each}
					</div>
				</Group>
			{:else}
				<Group flush>
					<EmptyState title={$_("settings.widgetSec.tabShimeji")} description={$_("settings.mascot.emptyDesc")} />
				</Group>
			{/if}
		{/if}
	</Section>
{/if}

<ContextMenu at={menu?.at ?? null} items={menu?.items ?? []} label={menu?.label ?? ""} onclose={() => (menu = null)} />

<style>
	.list-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: var(--space-6) 0 var(--space-3);
	}
	.mgrid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
		gap: var(--space-3);
	}
	/* 시메지 스프라이트는 픽셀·전신 비율이 잘리지 않도록 1:1 안에서 contain */
	.mgrid :global(.media img) {
		object-fit: contain;
		padding: var(--space-2);
	}
	.group-desc {
		margin: 0;
		padding-top: var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.range-inline {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.range-inline input[type="range"] {
		width: 140px;
		accent-color: var(--accent);
	}
	.num {
		min-width: 44px;
		text-align: right;
		font-size: var(--text-xs);
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.slot-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
		gap: var(--space-2);
		padding: var(--space-3) 0 var(--space-4);
	}
	.slot-card {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		padding: var(--space-3);
		background: var(--surface);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.slot-head {
		display: flex;
		align-items: flex-start;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.slot-title {
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.slot-hint {
		font-size: var(--text-xs);
		color: var(--text-faint);
		margin-top: 2px;
	}
	.thumb-list {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.thumb-item {
		position: relative;
		width: 56px;
		height: 56px;
		border-radius: var(--radius-sm);
		border: 1px solid var(--border);
		background: var(--bg-sunken);
		overflow: hidden;
		display: flex;
		align-items: center;
		justify-content: center;
	}
	.thumb-item img {
		max-width: 100%;
		max-height: 100%;
		object-fit: contain;
	}
	.thumb-del {
		position: absolute;
		top: 2px;
		right: 2px;
		width: 18px;
		height: 18px;
		border-radius: 50%;
		border: none;
		background: rgba(0, 0, 0, 0.65);
		color: #fff;
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		padding: 0;
		opacity: 0;
		transition: opacity 0.15s;
	}
	.thumb-item:hover .thumb-del,
	.thumb-del:focus-visible {
		opacity: 1;
	}
	.slot-empty {
		font-size: var(--text-xs);
		color: var(--text-faint);
		padding: var(--space-2) 0;
	}
	.dialogue-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-3) 0 var(--space-4);
	}
	.dialogue-field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
	}
	.dialogue-head {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.dialogue-label {
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.dialogue-hint {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
