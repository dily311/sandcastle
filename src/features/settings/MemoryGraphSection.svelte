<script lang="ts">
	// 기억 그래프 설정 탭 (5-P, 5-P-9, ADR-042):
	// - memory·summary 플러그인과 독립적으로 추출 API·모델·공용 임베딩·임계값·영어 프롬프트를 편집한다.
	// - 모든 프롬프트는 영어로 기본 제공되며 PromptSlotEditor로 사용자가 직접 확인·수정·복원할 수 있다.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import type { EmbeddingThresholds } from "$ipc/bindings";
	import { Button, Input, Select, Switch } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import EmbeddingConfigGroup from "./EmbeddingConfigGroup.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import { chatApiOptions, current, ensureLoaded, orNull, save } from "./pluginSettingForm.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";

	const src = { source: "memory_graph" };
	let rebuilding = $state(false);

	onMount(() => {
		ensureLoaded();
		if (!appSetting.value) void appSetting.load();
	});

	const cur = $derived(current());
	const mg = $derived(cur?.memoryGraph ?? null);
	// API 미지정 시에도 앱 기본 API 프로필 기준으로 추출 모델을 따로 고를 수 있게 한다 (5-P-9 2.3)
	const effectiveProfile = $derived(library.apis.find((a) => a.id === (mg?.apiProfileId || appSetting.value?.selectedApiProfile)));

	function parseThreshold(raw: string, fallback: number | null): number | null {
		if (!raw.trim()) return null;
		const n = Number(raw);
		if (!Number.isFinite(n)) return fallback;
		return Math.max(0, Math.min(1, Number(n.toFixed(3))));
	}

	function saveThreshold(key: keyof EmbeddingThresholds, raw: string) {
		if (!mg) return;
		const curThresholds: EmbeddingThresholds = mg.thresholds ?? { absFloor: null, localReinforceMin: null, relatedMin: null, tombstoneBlockMin: null };
		const next: EmbeddingThresholds = {
			...curThresholds,
			[key]: parseThreshold(raw, curThresholds[key]),
		};
		void save("memoryGraph", { thresholds: next });
	}

	async function rebuildIndex() {
		if (rebuilding) return;
		rebuilding = true;
		try {
			const count = await call(commands.rebuildMemoryGraphIndex(), src);
			toasts.success($_("settings.memoryGraphSec.rebuildDone", { values: { count } }));
		} finally {
			rebuilding = false;
		}
	}
</script>

<Section title={$_("settings.memoryGraphSec.title")} lead={$_("settings.memoryGraphSec.lead")}>
	{#if mg}
		<Group title={$_("settings.memoryGraphSec.extractGroup")}>
			<Row label={$_("settings.memoryGraphSec.api")} desc={$_("settings.memoryGraphSec.apiDesc")}>
				<Select
					value={mg.apiProfileId ?? ""}
					options={chatApiOptions($_("settings.summarySec.chatApi"))}
					onchange={(e) => save("memoryGraph", { apiProfileId: orNull(e.currentTarget.value) })}
				/>
			</Row>
			{#if effectiveProfile}
				<Row label={$_("settings.memoryGraphSec.model")} desc={$_("settings.summarySec.modelDesc")}>
					<ModelPicker
						profile={effectiveProfile}
						value={mg.model || null}
						onchange={(m) => save("memoryGraph", { model: m ?? "" })}
						label={$_("settings.memoryGraphSec.model")}
					/>
				</Row>
			{/if}
			<Row label={$_("settings.memoryGraphSec.confirmTail")} desc={$_("settings.memoryGraphSec.confirmTailDesc")}>
				<Input
					type="number"
					min="0"
					max="20"
					value={String(mg.confirmTail)}
					aria-label={$_("settings.memoryGraphSec.confirmTail")}
					onchange={(e) => save("memoryGraph", { confirmTail: Math.max(0, Math.min(20, Math.floor(Number(e.currentTarget.value)) || 0)) })}
				/>
			</Row>
			<Row label={$_("settings.memoryGraphSec.localSimple")} desc={$_("settings.memoryGraphSec.localSimpleDesc")} nowrap>
				<Switch checked={mg.localSimpleMode} label={$_("settings.memoryGraphSec.localSimple")} hideLabel onchange={(v) => save("memoryGraph", { localSimpleMode: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.memoryGraphSec.automationGroup")}>
			<Row label={$_("settings.memoryGraphSec.autoExtract")} desc={$_("settings.memoryGraphSec.autoExtractDesc")} nowrap>
				<Switch checked={mg.autoExtract} label={$_("settings.memoryGraphSec.autoExtract")} hideLabel onchange={(v) => save("memoryGraph", { autoExtract: v })} />
			</Row>
			<Row label={$_("settings.memoryGraphSec.autoPromote")} desc={$_("settings.memoryGraphSec.autoPromoteDesc")} nowrap>
				<Switch checked={mg.autoPromote} label={$_("settings.memoryGraphSec.autoPromote")} hideLabel onchange={(v) => save("memoryGraph", { autoPromote: v })} />
			</Row>
			<Row label={$_("settings.memoryGraphSec.autoDeleteSource")} desc={$_("settings.memoryGraphSec.autoDeleteSourceDesc")} nowrap>
				<Switch checked={mg.autoDeleteOnSourceDelete} label={$_("settings.memoryGraphSec.autoDeleteSource")} hideLabel onchange={(v) => save("memoryGraph", { autoDeleteOnSourceDelete: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.memoryGraphSec.embedGroup")}>
			<EmbeddingConfigGroup idPrefix="mg" />
			<Row label={$_("settings.memoryGraphSec.rebuild")} desc={$_("settings.memoryGraphSec.rebuildDesc")} nowrap>
				<Button size="sm" loading={rebuilding} onclick={rebuildIndex}>{$_("settings.memoryGraphSec.rebuildBtn")}</Button>
			</Row>
			<details class="adv">
				<summary>{$_("settings.memoryGraphSec.thresholdsSummary")}</summary>
				<div class="adv-body">
					<Row label={$_("settings.memoryGraphSec.threshAbsFloor")} desc={$_("settings.memoryGraphSec.threshAbsFloorDesc")}>
						<Input
							type="number"
							min="0"
							max="1"
							step="0.01"
							placeholder="0.55"
							value={mg.thresholds?.absFloor != null ? String(mg.thresholds.absFloor) : ""}
							aria-label={$_("settings.memoryGraphSec.threshAbsFloor")}
							onchange={(e) => saveThreshold("absFloor", e.currentTarget.value)}
						/>
					</Row>
					<Row label={$_("settings.memoryGraphSec.threshReinforce")} desc={$_("settings.memoryGraphSec.threshReinforceDesc")}>
						<Input
							type="number"
							min="0"
							max="1"
							step="0.01"
							placeholder="0.93"
							value={mg.thresholds?.localReinforceMin != null ? String(mg.thresholds.localReinforceMin) : ""}
							aria-label={$_("settings.memoryGraphSec.threshReinforce")}
							onchange={(e) => saveThreshold("localReinforceMin", e.currentTarget.value)}
						/>
					</Row>
					<Row label={$_("settings.memoryGraphSec.threshRelated")} desc={$_("settings.memoryGraphSec.threshRelatedDesc")}>
						<Input
							type="number"
							min="0"
							max="1"
							step="0.01"
							placeholder="0.80"
							value={mg.thresholds?.relatedMin != null ? String(mg.thresholds.relatedMin) : ""}
							aria-label={$_("settings.memoryGraphSec.threshRelated")}
							onchange={(e) => saveThreshold("relatedMin", e.currentTarget.value)}
						/>
					</Row>
					<Row label={$_("settings.memoryGraphSec.threshTombstone")} desc={$_("settings.memoryGraphSec.threshTombstoneDesc")}>
						<Input
							type="number"
							min="0"
							max="1"
							step="0.01"
							placeholder="0.92"
							value={mg.thresholds?.tombstoneBlockMin != null ? String(mg.thresholds.tombstoneBlockMin) : ""}
							aria-label={$_("settings.memoryGraphSec.threshTombstone")}
							onchange={(e) => saveThreshold("tombstoneBlockMin", e.currentTarget.value)}
						/>
					</Row>
				</div>
			</details>
		</Group>

		<Group title={$_("settings.memoryGraphSec.promptsGroup")}>
			<PromptSlotEditor key="memoryGraphExtract" desc={$_("settings.memoryGraphSec.promptExtractDesc")} />
			<PromptSlotEditor key="memoryGraphStaticHeader" desc={$_("settings.memoryGraphSec.promptStaticHeaderDesc")} />
			<PromptSlotEditor key="memoryGraphRecallHeader" desc={$_("settings.memoryGraphSec.promptRecallHeaderDesc")} />
		</Group>
	{/if}
</Section>

<style>
	.adv {
		border-top: 1px solid var(--border);
		padding-top: var(--space-2);
	}
	.adv summary {
		cursor: pointer;
		font-size: var(--text-sm);
		color: var(--text-muted);
		padding: var(--space-1) 0;
	}
	.adv-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-top: var(--space-2);
	}
</style>
