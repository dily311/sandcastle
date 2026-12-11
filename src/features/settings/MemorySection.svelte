<script lang="ts">
	// 통합 메모리 설정: 기억 방식은 간단(대화 요약) / 고급(기억 그래프 + 뜻 검색) 중 선택.
	// 고급일 때만 공용 임베딩 공급자와 그래프·검색 하위 탭을 보인다.
	import { onMount, tick } from "svelte";
	import { CircleAlert, CircleCheck } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import type { EmbeddingThresholds, MemoryMode, MemoryStatus, SearchHit } from "$ipc/bindings";
	import { Button, Input, Segmented, Select, Switch } from "$shared/ui";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import MemoryIndex from "$features/memory/MemoryIndex.svelte";
	import MemorySearch from "$features/memory/MemorySearch.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import EmbeddingConfigGroup from "./EmbeddingConfigGroup.svelte";
	import Fold from "./Fold.svelte";
	import { memoryReadiness } from "./memoryReadiness";
	import { call, commands } from "$shared/ipc/client";
	import { nav } from "$app/nav.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { apiOptions, chatApiOptions, current, ensureLoaded, orNull, save } from "./pluginSettingForm.svelte";
	import { library } from "$features/character/library.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";

	type SubTab = "graph" | "summary" | "search";
	let { initialSub }: { initialSub?: string } = $props();

	const cur = $derived(current());
	const mode = $derived<MemoryMode>(cur?.memory?.mode ?? "simple");
	const hasGraph = $derived(mode === "advanced");
	const hasSummary = $derived(mode === "simple");
	const hasSearch = $derived(hasGraph);
	const usesEmbedding = $derived(hasGraph);

	const MODES = $derived<{ value: MemoryMode; label: string }[]>([
		{ value: "simple", label: $_("settings.memorySec.modeSimple") },
		{ value: "advanced", label: $_("settings.memorySec.modeAdvanced") },
	]);
	// 요약 언어: 값은 프롬프트에 그대로 들어가는 영어 이름 (백엔드 app_prompts::SUMMARY_LANGUAGES와 같은 목록), 빈 값 = 대화와 같은 언어
	const SUMMARY_LANGS = $derived([
		{ value: "", label: $_("settings.memorySec.summaryLangPlaceholder") },
		{ value: "Korean", label: $_("settings.memorySec.langKorean") },
		{ value: "English", label: $_("settings.memorySec.langEnglish") },
		{ value: "Japanese", label: $_("settings.memorySec.langJapanese") },
		{ value: "Simplified Chinese", label: $_("settings.memorySec.langChinese") },
	]);
	function setMode(m: MemoryMode) {
		if (m === mode) return;
		void save("memory", { mode: m });
	}

	const subOptions = $derived<{ value: SubTab; label: string }[]>([
		...(hasSummary ? [{ value: "summary" as const, label: $_("settings.tabs.summary") }] : []),
		...(hasGraph ? [{ value: "graph" as const, label: $_("settings.memorySec.subGraph") }] : []),
		...(hasSearch ? [{ value: "search" as const, label: $_("settings.memorySec.subSearch") }] : []),
	]);

	let selectedSub = $state<SubTab | null>(null);
	$effect(() => {
		if (initialSub === "graph" || initialSub === "summary" || initialSub === "search") {
			selectedSub = initialSub;
		}
	});
	const activeSub = $derived<SubTab | null>(
		selectedSub && subOptions.some((o) => o.value === selectedSub) ? selectedSub : (subOptions[0]?.value ?? null),
	);

	onMount(() => {
		ensureLoaded();
		if (!appSetting.value) void appSetting.load();
		if (hasSearch) void refresh();
	});

	const mg = $derived(cur?.memoryGraph ?? null);
	const effectiveMgProfile = $derived(library.apis.find((a) => a.id === (mg?.apiProfileId || appSetting.value?.selectedApiProfile)));

	// ---- 고급 모드 준비 상태: 빠진 설정을 누르면 그 자리로 이동 ----
	const readiness = $derived(
		cur && mg
			? memoryReadiness({
					embedApiId: cur.memory.apiProfileId,
					embedModel: cur.memory.model,
					extractApiId: mg.apiProfileId,
					apiIds: library.apis.map((a) => a.id),
					autoExtract: mg.autoExtract,
				})
			: null,
	);
	async function jumpTo(anchor: string, sub?: SubTab) {
		if (sub) selectedSub = sub;
		await tick();
		document.getElementById(anchor)?.scrollIntoView({ behavior: "smooth", block: "center" });
	}

	// ---- 메모리 검색 상태 ----
	let capDraft = $state<number | null>(null);
	let status = $state<MemoryStatus | null>(null);
	const src = { source: "memory" };
	const mgSrc = { source: "memory_graph" };
	let rebuilding = $state(false);

	async function refresh() {
		status = await call(commands.getMemoryStatus(), { ...src, silent: true }).catch(() => null);
	}
	$effect(() => {
		if (activeSub === "search" && !status) void refresh();
	});

	const SCOPES = $derived([
		{ value: "conversation", label: $_("settings.more.memScopeConv") },
		{ value: "character", label: $_("settings.more.memScopeChar") },
		{ value: "all", label: $_("settings.more.memScopeAll") },
	]);
	const mb = (n: number) => (n / 1024 / 1024).toFixed(1);
	const int = (v: string, min: number, fallback: number) => Math.max(min, Math.floor(Number(v)) || fallback);

	async function purge(kind: "other" | "orphans" | "all") {
		const msg = {
			other: $_("settings.more.memPurgeOther"),
			orphans: $_("settings.more.memPurgeOrphans"),
			all: $_("settings.more.memPurgeAll"),
		}[kind];
		if (!(await confirmAction({ title: $_("settings.more.memPurgeTitle"), message: msg, confirmLabel: $_("settings.more.memPurgeBtn") }))) return;
		const n = await call(commands.purgeMemory(kind), src);
		toasts.success(kind === "all" ? $_("settings.more.deletedToast") : $_("settings.more.memPurgedChunks", { values: { count: n } }));
		await refresh();
	}
	function open(h: SearchHit) {
		const charId = library.conversation(h.conversationId)?.characterId;
		void nav.go({ page: "character", charId, convId: h.conversationId, msgId: h.firstMessageId });
	}

	// ---- 기억 그래프 상태 ----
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
			const count = await call(commands.rebuildMemoryGraphIndex(), mgSrc);
			toasts.success($_("settings.memoryGraphSec.rebuildDone", { values: { count } }));
		} finally {
			rebuilding = false;
		}
	}
</script>

<Section title={$_("settings.memorySec.unifiedTitle")} lead={$_("settings.memorySec.unifiedLead")}>
	{#if cur}
		<Group title={$_("settings.memorySec.modeGroup")}>
			<Row label={$_("settings.memorySec.mode")} desc={$_("settings.memorySec.modeDesc")}>
				<Segmented label={$_("settings.memorySec.mode")} value={mode} options={MODES} onchange={setMode} />
			</Row>
			<Row label={$_("settings.memorySec.summaryLang")} desc={$_("settings.memorySec.summaryLangDesc")}>
				<Select
					value={SUMMARY_LANGS.some((o) => o.value === cur.memory.summaryLanguage) ? cur.memory.summaryLanguage : ""}
					options={SUMMARY_LANGS}
					aria-label={$_("settings.memorySec.summaryLang")}
					onchange={(e) => save("memory", { summaryLanguage: e.currentTarget.value })}
				/>
			</Row>
			<Row label={$_("settings.memorySec.outputTokens")} desc={$_("settings.memorySec.outputTokensDesc")}>
				<Input
					type="number"
					min="500"
					max="32000"
					step="500"
					value={String(cur.memory.summaryOutputTokens)}
					aria-label={$_("settings.memorySec.outputTokens")}
					onchange={(e) => save("memory", { summaryOutputTokens: Math.max(500, Math.min(32000, Math.floor(Number(e.currentTarget.value)) || 3000)) })}
				/>
			</Row>
		</Group>
		{#if hasGraph && readiness}
			{@const items = [
				{ ok: readiness.embed, label: $_("settings.memorySec.readyEmbed"), state: readiness.embed ? $_("settings.memorySec.readyOk") : $_("settings.memorySec.readyMissing"), go: () => jumpTo("mem-embed") },
				{ ok: readiness.extract, label: $_("settings.memorySec.readyExtract"), state: readiness.extract ? $_("settings.memorySec.readyOk") : $_("settings.memorySec.readyMissing"), go: () => jumpTo("mem-extract", "graph") },
				{ ok: readiness.autoExtract, label: $_("settings.memorySec.readyAuto"), state: readiness.autoExtract ? $_("settings.memorySec.readyAutoOn") : $_("settings.memorySec.readyAutoOff"), go: () => jumpTo("mem-auto", "graph") },
			]}
			<Group title={$_("settings.memorySec.readyTitle")} help={$_("settings.memorySec.readyHint")} flush>
				<ul class="ready">
					{#each items as it (it.label)}
						<li>
							<button type="button" class="ready-item" class:ok={it.ok} onclick={it.go}>
								{#if it.ok}<CircleCheck size={16} />{:else}<CircleAlert size={16} />{/if}
								<span class="ready-label">{it.label}</span>
								<span class="ready-state">{it.state}</span>
							</button>
						</li>
					{/each}
				</ul>
			</Group>
		{/if}
		<Group title={$_("settings.memorySec.refGroup")} help={$_("settings.memorySec.refLead")}>
			<Row label={$_("settings.memorySec.refCharacter")} desc={$_("settings.memorySec.refCharacterDesc")} nowrap>
				<Switch checked={cur.memory.summarySendCharacter} label={$_("settings.memorySec.refCharacter")} hideLabel onchange={(v) => save("memory", { summarySendCharacter: v })} />
			</Row>
			<Row label={$_("settings.memorySec.refPersona")} desc={$_("settings.memorySec.refPersonaDesc")} nowrap>
				<Switch checked={cur.memory.summarySendPersona} label={$_("settings.memorySec.refPersona")} hideLabel onchange={(v) => save("memory", { summarySendPersona: v })} />
			</Row>
			<Row label={$_("settings.memorySec.refWorldInfo")} desc={$_("settings.memorySec.refWorldInfoDesc")} nowrap>
				<Switch checked={cur.memory.summarySendWorldInfo} label={$_("settings.memorySec.refWorldInfo")} hideLabel onchange={(v) => save("memory", { summarySendWorldInfo: v })} />
			</Row>
			{#if cur.memory.summarySendCharacter || cur.memory.summarySendPersona || cur.memory.summarySendWorldInfo}
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="memoryReferenceHeader" desc={$_("settings.memorySec.refHeaderDesc")} />
				</Fold>
			{/if}
		</Group>
		<Group title={$_("settings.memorySec.profileGroup")} help={$_("settings.memorySec.profileLead")}>
			<Row label={$_("settings.memorySec.profileUpdate")} desc={$_("settings.memorySec.profileUpdateDesc")} nowrap>
				<Switch checked={cur.memory.profileUpdate} label={$_("settings.memorySec.profileUpdate")} hideLabel onchange={(v) => save("memory", { profileUpdate: v })} />
			</Row>
			{#if cur.memory.profileUpdate}
				<Row label={$_("settings.memorySec.profileReplace")} desc={$_("settings.memorySec.profileReplaceDesc")} nowrap>
					<Switch checked={cur.memory.profileReplace} label={$_("settings.memorySec.profileReplace")} hideLabel onchange={(v) => save("memory", { profileReplace: v })} />
				</Row>
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="memoryProfileCheck" desc={$_("settings.memorySec.profileCheckDesc")} vars={"{{char}} · {{user}}"} />
					<PromptSlotEditor key="memoryProfileUpdate" desc={$_("settings.memorySec.profilePromptDesc")} vars={"{{char}} · {{user}} · {{profile_output}}"} />
					{#if !cur.memory.profileReplace}
						<PromptSlotEditor key="memoryProfileHeader" desc={$_("settings.memorySec.profileHeaderDesc")} />
					{/if}
				</Fold>
			{/if}
		</Group>
		<Group title={$_("settings.memorySec.chaptersGroup")} help={$_("settings.memorySec.chaptersLead")}>
			<Row label={$_("settings.memorySec.chaptersOn")} desc={$_("settings.memorySec.chaptersOnDesc")} nowrap>
				<Switch checked={cur.memory.autoChapters} label={$_("settings.memorySec.chaptersOn")} hideLabel onchange={(v) => save("memory", { autoChapters: v })} />
			</Row>
			{#if cur.memory.autoChapters}
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="memoryChapters" desc={$_("settings.memorySec.chaptersPromptDesc")} vars={"{{chapter_output}}"} />
				</Fold>
			{/if}
		</Group>
		{#if hasGraph}
			<Group title={$_("settings.memorySec.relationsGroup")} help={$_("settings.memorySec.relationsLead")}>
				<Row label={$_("settings.memorySec.relationsOn")} desc={$_("settings.memorySec.relationsOnDesc")} nowrap>
					<Switch checked={cur.memory.relationSnapshots} label={$_("settings.memorySec.relationsOn")} hideLabel onchange={(v) => save("memory", { relationSnapshots: v })} />
				</Row>
				{#if cur.memory.relationSnapshots}
					<Fold summary={$_("settings.memorySec.promptsFold")}>
						<PromptSlotEditor key="memoryRelationsCheck" desc={$_("settings.memorySec.relationsCheckDesc")} vars={"{{relations_prev}}"} />
						<PromptSlotEditor key="memoryRelations" desc={$_("settings.memorySec.relationsPromptDesc")} vars={"{{relations_prev}} · {{relations_output}}"} />
					</Fold>
				{/if}
			</Group>
		{/if}
		<Group title={$_("settings.memorySec.notesGroup")} help={$_("settings.memorySec.notesLead")}>
			<Row label={$_("settings.memorySec.notesOn")} desc={$_("settings.memorySec.notesOnDesc")} nowrap>
				<Switch checked={cur.memory.aiNotes} label={$_("settings.memorySec.notesOn")} hideLabel onchange={(v) => save("memory", { aiNotes: v })} />
			</Row>
			{#if cur.memory.aiNotes}
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="memoryNotesRule" desc={$_("settings.memorySec.notesRuleDesc")} vars={"{{char}} · {{user}}"} />
					<PromptSlotEditor key="memoryNotesBlock" desc={$_("settings.memorySec.notesBlockDesc")} />
				</Fold>
			{/if}
		</Group>
		{#if usesEmbedding}
			<div id="mem-embed" class="anchor">
				<Group title={$_("settings.memorySec.sharedEmbedGroup")}>
					<EmbeddingConfigGroup idPrefix="mem" />
				</Group>
			</div>
		{/if}

		{#if subOptions.length > 1 && activeSub}
			<div class="subbar">
				<Segmented label={$_("settings.memorySec.subTabAria")} value={activeSub} options={subOptions} onchange={(v) => (selectedSub = v)} />
			</div>
		{/if}

		{#if activeSub === "graph" && mg}
			<div id="mem-extract" class="anchor">
				<Group title={$_("settings.memoryGraphSec.extractGroup")}>
					<Row label={$_("settings.memoryGraphSec.api")} desc={$_("settings.memoryGraphSec.apiDesc")}>
						<Select
							value={mg.apiProfileId ?? ""}
							options={chatApiOptions($_("settings.summarySec.chatApi"))}
							onchange={(e) => save("memoryGraph", { apiProfileId: orNull(e.currentTarget.value) })}
						/>
					</Row>
					{#if effectiveMgProfile}
						<Row label={$_("settings.memoryGraphSec.model")} desc={$_("settings.summarySec.modelDesc")}>
							<ModelPicker
								profile={effectiveMgProfile}
								value={mg.model || null}
								onchange={(m) => save("memoryGraph", { model: m ?? "" })}
								label={$_("settings.memoryGraphSec.model")}
							/>
						</Row>
					{/if}
					<div id="mem-auto" class="anchor">
						<Row label={$_("settings.memoryGraphSec.autoExtract")} desc={$_("settings.memoryGraphSec.autoExtractDesc")} nowrap>
							<Switch checked={mg.autoExtract} label={$_("settings.memoryGraphSec.autoExtract")} hideLabel onchange={(v) => save("memoryGraph", { autoExtract: v })} />
						</Row>
					</div>
				</Group>
			</div>

			<Group>
				<Fold summary={$_("settings.memorySec.detailFold")}>
					<Row label={$_("settings.memoryGraphSec.summaryEvery")} desc={$_("settings.memoryGraphSec.summaryEveryDesc")}>
						<Input
							type="number"
							min="4"
							max="50"
							value={String(mg.summaryEvery)}
							aria-label={$_("settings.memoryGraphSec.summaryEvery")}
							onchange={(e) => save("memoryGraph", { summaryEvery: Math.max(4, Math.min(50, Math.floor(Number(e.currentTarget.value)) || 10)) })}
							/>
							</Row>
							<Row label={$_("settings.memoryGraphSec.stateSnapshot")} desc={$_("settings.memoryGraphSec.stateSnapshotDesc")} nowrap>
								<Switch checked={mg.stateSnapshot} label={$_("settings.memoryGraphSec.stateSnapshot")} hideLabel onchange={(v) => save("memoryGraph", { stateSnapshot: v })} />
							</Row>
							<Row label={$_("settings.memoryGraphSec.keepRaw")} desc={$_("settings.memoryGraphSec.keepRawDesc")}>
								<Input
									type="number"
									min="0"
									max="40"
									value={String(mg.keepRawMessages)}
									aria-label={$_("settings.memoryGraphSec.keepRaw")}
									onchange={(e) => save("memoryGraph", { keepRawMessages: Math.max(0, Math.min(40, Math.floor(Number(e.currentTarget.value)) || 0)) })}
								/>
							</Row>
					<Row label={$_("settings.memoryGraphSec.recallQuotes")} desc={$_("settings.memoryGraphSec.recallQuotesDesc")}>
						<Select
							value={mg.recallQuotes}
							options={[
								{ value: "off", label: $_("settings.memoryGraphSec.quotesOff") },
								{ value: "important", label: $_("settings.memoryGraphSec.quotesImportant") },
								{ value: "all", label: $_("settings.memoryGraphSec.quotesAll") },
							]}
							onchange={(e) => save("memoryGraph", { recallQuotes: e.currentTarget.value as "off" | "important" | "all" })}
						/>
					</Row>
					{#if plugins.on("translate")}
						<Row label={$_("settings.memoryGraphSec.translateSummary")} desc={$_("settings.memoryGraphSec.translateSummaryDesc")} nowrap>
							<Switch
								checked={mg.translateSummary}
								label={$_("settings.memoryGraphSec.translateSummary")}
								hideLabel
								onchange={(v) => save("memoryGraph", { translateSummary: v })}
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
									placeholder="0.35"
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
									placeholder="0.94"
									value={mg.thresholds?.tombstoneBlockMin != null ? String(mg.thresholds.tombstoneBlockMin) : ""}
									aria-label={$_("settings.memoryGraphSec.threshTombstone")}
									onchange={(e) => saveThreshold("tombstoneBlockMin", e.currentTarget.value)}
								/>
							</Row>
						</div>
					</details>
				</Fold>
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="memoryGraphExtract" desc={$_("settings.memoryGraphSec.promptExtractDesc")} vars={"{{summary_lang}}"} />
					<PromptSlotEditor key="memoryGraphStaticHeader" desc={$_("settings.memoryGraphSec.promptStaticHeaderDesc")} />
					<PromptSlotEditor key="memoryGraphRecallHeader" desc={$_("settings.memoryGraphSec.promptRecallHeaderDesc")} />
					<PromptSlotEditor key="memoryGraphSummarize" desc={$_("settings.memoryGraphSec.promptSummarizeDesc")} vars={"{{summary_lang}}"} />
					<PromptSlotEditor key="memoryGraphStoryHeader" desc={$_("settings.memoryGraphSec.promptStoryHeaderDesc")} />
					<PromptSlotEditor key="memoryGraphStateHeader" desc={$_("settings.memoryGraphSec.promptStateHeaderDesc")} />
					<PromptSlotEditor key="memoryGraphRollupRewrite" desc={$_("settings.memoryGraphSec.promptRollupRewriteDesc")} vars={"{{summary_lang}}"} />
				</Fold>
			</Group>
		{:else if activeSub === "summary"}
			<Group title={$_("settings.summarySec.title")}>
				<Row label={$_("settings.summarySec.api")}>
					<Select value={cur.summary.apiProfileId ?? ""} options={apiOptions($_("settings.summarySec.chatApi"))} onchange={(e) => save("summary", { apiProfileId: orNull(e.currentTarget.value) })} />
				</Row>
				{#if cur.summary.apiProfileId}
					<Row label={$_("settings.summarySec.model")} desc={$_("settings.summarySec.modelDesc")}>
						<ModelPicker profile={library.apis.find((a) => a.id === cur.summary.apiProfileId)} value={cur.summary.model || null} onchange={(m) => save("summary", { model: m ?? "" })} label={$_("settings.summarySec.model")} />
					</Row>
				{/if}
			</Group>
			<Group>
				<Fold summary={$_("settings.memorySec.promptsFold")}>
					<PromptSlotEditor key="summary" desc={$_("settings.summarySec.promptDesc")} vars={"{max} · {{summary_lang}}"} />
				</Fold>
			</Group>
		{:else if activeSub === "search"}
			<Group title={$_("settings.memorySec.indexGroup")}>
				<Row label={$_("settings.memorySec.tokenCap")} desc={$_("settings.memorySec.tokenCapDesc")}>
					<div class="cap">
						<input
							type="range"
							min="1000"
							max="200000"
							step="1000"
							aria-label={$_("settings.memorySec.tokenCap")}
							value={capDraft ?? cur.memory.tokenCap}
							style:--pct="{(((capDraft ?? cur.memory.tokenCap) - 1000) / 199000) * 100}%"
							oninput={(e) => (capDraft = Number(e.currentTarget.value))}
							onchange={(e) => {
								void save("memory", { tokenCap: int(e.currentTarget.value, 1000, 200000) });
								capDraft = null;
							}}
						/>
						<b>{(capDraft ?? cur.memory.tokenCap).toLocaleString()}</b>
					</div>
				</Row>
				<Row label={$_("settings.memorySec.indexAll")} desc={$_("settings.memorySec.indexAllDesc")}>
					<MemoryIndex onDone={refresh} />
				</Row>
				{#if status}
					<Row label={$_("settings.memorySec.status")} desc={$_("settings.memorySec.statusDesc")}>
						<span class="stat">{$_("settings.more.memStat", { values: { current: status.chunksCurrent, other: status.chunksOther, mb: mb(status.fileBytes) } })}</span>
					</Row>
				{/if}
				<Row label={$_("settings.more.memCleanup")} desc={$_("settings.more.memCleanupDesc")}>
					<div class="pair">
						<Button size="sm" onclick={() => purge("other")}>{$_("settings.more.memPurgeOtherBtn")}</Button>
						<Button size="sm" onclick={() => purge("orphans")}>{$_("settings.more.memPurgeOrphansBtn")}</Button>
						<Button size="sm" variant="danger" onclick={() => purge("all")}>{$_("settings.more.memPurgeAllBtn")}</Button>
					</div>
				</Row>
			</Group>
			<Group title={$_("settings.more.memAutoRecallGroup")}>
				<Row label={$_("settings.more.memAutoRecall")} desc={$_("settings.more.memAutoRecallDesc")} nowrap>
					<Switch checked={cur.memory.autoRecall} label={$_("settings.more.memAutoRecall")} hideLabel onchange={(v) => save("memory", { autoRecall: v })} />
				</Row>
				{#if cur.memory.autoRecall}
					<Row label={$_("settings.more.memRecallScope")} desc={$_("settings.more.memRecallScopeDesc")}>
						<Select value={cur.memory.recallScope} options={SCOPES} onchange={(e) => save("memory", { recallScope: e.currentTarget.value })} />
					</Row>
					<Row label={$_("settings.more.memRecallTokens")} desc={$_("settings.more.memRecallTokensDesc")}>
						<Input type="number" min="100" value={String(cur.memory.recallTokens)} onchange={(e) => save("memory", { recallTokens: int(e.currentTarget.value, 100, 1500) })} />
					</Row>
					<Row label={$_("settings.more.memRecallTopK")} desc={$_("settings.more.memRecallTopKDesc")}>
						<Input type="number" min="1" max="10" value={String(cur.memory.recallTopK)} onchange={(e) => save("memory", { recallTopK: Math.min(10, int(e.currentTarget.value, 1, 4)) })} />
					</Row>
				{/if}
			</Group>
			<Group title={$_("settings.more.memSearchGroup")}>
				<MemorySearch onopen={open} />
			</Group>
		{/if}
	{/if}
</Section>

<style>
	.subbar {
		display: flex;
		margin: var(--space-3) 0;
	}
	.pair {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.stat {
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.cap {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		min-width: min(260px, 100%);
		width: 100%;
	}
	.cap input[type="range"] {
		flex: 1;
		min-width: 0;
		accent-color: var(--accent);
		cursor: pointer;
	}
	.cap b {
		min-width: 6ch;
		text-align: right;
		font-variant-numeric: tabular-nums;
		font-weight: 600;
	}
	.anchor {
		scroll-margin-top: var(--space-6);
	}
	.ready {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.ready-item {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-md);
		background: none;
		color: var(--warning, var(--text));
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.ready-item:hover {
		background: var(--bg-hover, var(--bg));
	}
	.ready-item.ok {
		color: var(--text-muted);
	}
	.ready-label {
		flex: 1;
		color: var(--text);
	}
	.ready-state {
		font-size: var(--text-sm);
	}
	.adv {
		margin-top: var(--space-2);
		border-top: 1px solid var(--border);
		padding-top: var(--space-2);
	}
	.adv summary {
		cursor: pointer;
		font-size: var(--text-sm);
		color: var(--text-muted);
		user-select: none;
		padding: var(--space-1) 0;
	}
	.adv-body {
		padding-top: var(--space-2);
	}
</style>
