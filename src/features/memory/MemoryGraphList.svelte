<script lang="ts">
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	// 기억 그래프 목록 뷰 (5-P-2, 5-P-10, ADR-042):
	// - 현재 대화 + phoneLink 상대 shared + SNS 기억 조회, 출처 배지 표시
	// - 이중 시간축(사실 유효 시간 validFromStory/validUntilStory vs 시스템 기록 시간 createdAt/updatedAt) 구분 표시·편집
	// - 변경 이력(memory_node_revisions) 조회 및 과거 리비전 복원, 대체된(superseded) 노드 재활성화
	// - ContextMeter 회상 히트 클릭 시 해당 노드로 스크롤·강조 점프
	import { ArrowUpRight, Check, Columns3, Ellipsis, History, Languages, Lock, LockOpen, Pencil, Pin, PinOff, ListFilter, Plus, RotateCcw, Search, Link2, Unlink2, Trash2, Undo2, X } from "@lucide/svelte";
	import MemoryBoard from "./MemoryBoard.svelte";
	import { memoryTranslate } from "./memoryTranslate.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import type {
		MemoryFrame,
		MemoryNode,
		MemoryNodeRevision,
		MemoryProposal,
		MemorySubjectType,
		EventStatus,
		MemoryType,
		NodeLifecycle,
		PromotionState,
	} from "$ipc/bindings";
	import { Badge, Button, ContextMenu, HelpTip, IconButton, Input, Select, Textarea, type MenuItem } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import type { Conversation } from "$features/character/library.svelte";

	let {
		conv,
		onopen,
		focusNodeId = null,
		onmutated,
		onsearch,
		reloadKey = 0,
	}: {
		conv: Conversation;
		onopen: (conversationId: string, messageId: string) => void;
		focusNodeId?: string | null;
		onmutated?: () => void;
		/** 있으면 머리줄에 뜻 검색 단추 */
		onsearch?: () => void;
		/** 바뀌면 다시 읽는다 (위의 기억 만들기가 끝났을 때) */
		reloadKey?: number;
	} = $props();

	const src = { source: "memory_graph" };

	let listEl = $state<HTMLUListElement | null>(null);
	let nodes = $state<MemoryNode[]>([]);
	let proposals = $state<MemoryProposal[]>([]);
	let loading = $state(false);
	let filtersOpen = $state(false);
	let boardOpen = $state(false);
	let highlightedId = $state<string | null>(null);

	// 필터 상태
	let lifecycleFilter = $state<NodeLifecycle>("active");
	let frameFilter = $state<"" | MemoryFrame>("");
	let subjectFilter = $state<"" | MemorySubjectType>("");
	let promoFilter = $state<"" | PromotionState>("");
	let staleOnly = $state(false);
	/** 기본값이 아닌 필터가 하나라도 있으면 필터 단추를 켜진 모양으로 */
	const filtered = $derived(lifecycleFilter !== "active" || frameFilter !== "" || subjectFilter !== "" || promoFilter !== "" || staleOnly);

	// 수동 추가 폼: 기본은 내용 한 칸, 종류·키워드·기간은 '더 정하기'로 펼침
	let adding = $state(false);
	let addMoreOpen = $state(false);
	let newFrame = $state<MemoryFrame>("story");
	let newType = $state<MemoryType>("fact");
	let newSubjectType = $state<MemorySubjectType>("unknown");
	let newContent = $state("");
	let newKeywords = $state("");
	let newValidFromStory = $state("");
	let newValidUntilStory = $state("");

	// 인라인 편집 상태
	let editingId = $state<string | null>(null);
	let editContent = $state("");
	let editSubjectType = $state<MemorySubjectType>("unknown");
	let editKeywords = $state("");
	let editValidFromStory = $state("");
	let editValidUntilStory = $state("");
	let editEventStatus = $state<EventStatus | "">("");

	// 리비전 이력 드로어 상태
	let historyNodeId = $state<string | null>(null);
	let revisions = $state<MemoryNodeRevision[]>([]);
	let loadingHistory = $state(false);

	const filteredNodes = $derived(staleOnly ? nodes.filter((n) => n.sourceStale) : nodes);
	// 번역해서 보기 (M66): 메모리 탭 공용 스위치
	onMount(() => memoryTranslate.register(() => filteredNodes.map((n) => n.content)));
	$effect(() => {
		void filteredNodes;
		memoryTranslate.refresh();
	});

	const proposalsByTarget = $derived.by(() => {
		const map = new Map<string, MemoryProposal[]>();
		for (const p of proposals) {
			const list = map.get(p.targetNodeId) ?? [];
			list.push(p);
			map.set(p.targetNodeId, list);
		}
		return map;
	});

	async function load() {
		loading = true;
		try {
			const [list, propsList] = await Promise.all([
				call(
					commands.listMemoryGraphNodes(conv.id, lifecycleFilter, promoFilter || null, frameFilter || null, subjectFilter || null),
					{ ...src, silent: true },
				).catch(() => [] as MemoryNode[]),
				call(commands.listMemoryGraphProposals(conv.id), { ...src, silent: true }).catch(() => [] as MemoryProposal[]),
			]);
			nodes = list;
			proposals = propsList;
		} finally {
			loading = false;
		}
	}

	async function reloadAfterChange() {
		await load();
		onmutated?.();
	}

	$effect(() => {
		void conv.id;
		void reloadKey;
		void lifecycleFilter;
		void frameFilter;
		void subjectFilter;
		void promoFilter;
		void load();
	});

	// ContextMeter 회상 히트 클릭 점프: 필터를 active로 맞추고 해당 노드로 스크롤·강조
	$effect(() => {
		const target = focusNodeId;
		if (!target) return;
		if (lifecycleFilter !== "active") lifecycleFilter = "active";
		if (frameFilter !== "") frameFilter = "";
		if (subjectFilter !== "") subjectFilter = "";
		if (promoFilter !== "") promoFilter = "";
		if (staleOnly) staleOnly = false;
		highlightedId = target;
		const timer = setTimeout(() => {
			const el = listEl?.querySelector<HTMLElement>(`[data-node-id="${CSS.escape(target)}"]`);
			el?.scrollIntoView({ behavior: "smooth", block: "center" });
		}, 120);
		const clearTimer = setTimeout(() => {
			if (highlightedId === target) highlightedId = null;
		}, 2800);
		return () => {
			clearTimeout(timer);
			clearTimeout(clearTimer);
		};
	});

	function parseKeywords(raw: string): string[] {
		return raw
			.split(",")
			.map((s) => s.trim())
			.filter(Boolean);
	}

	async function createManual() {
		const text = newContent.trim();
		if (!text) return;
		await call(
			commands.createMemoryGraphNode({
				conversationId: conv.id,
				frame: newFrame,
				type: newType,
				subjectType: newSubjectType,
				content: text,
				keywords: parseKeywords(newKeywords),
				importance: 0.7,
				pinned: false,
				locked: true,
				validFromReal: null,
				validUntilReal: null,
				validFromStory: newValidFromStory.trim() || null,
				validUntilStory: newValidUntilStory.trim() || null,
			}),
			src,
		);
		newContent = "";
		newSubjectType = "unknown";
		newKeywords = "";
		newValidFromStory = "";
		newValidUntilStory = "";
		adding = false;
		addMoreOpen = false;
		await reloadAfterChange();
	}

	function beginEdit(n: MemoryNode) {
		editingId = n.id;
		editContent = n.content;
		editSubjectType = n.subjectType;
		editKeywords = n.keywords.join(", ");
		editValidFromStory = n.validFromStory ?? "";
		editValidUntilStory = n.validUntilStory ?? "";
		editEventStatus = n.eventStatus ?? "";
	}

	async function saveEdit(n: MemoryNode) {
		const text = editContent.trim();
		if (!text) return;
		await call(
			commands.editMemoryGraphNode({
				nodeId: n.id,
				expectedRev: n.rev,
				content: text,
				type: null,
				subjectType: editSubjectType,
				keywords: parseKeywords(editKeywords),
				pinned: null,
				locked: null,
				updateValidity: true,
				validFromReal: n.validFromReal,
				validUntilReal: n.validUntilReal,
				validFromStory: editValidFromStory.trim() || null,
				validUntilStory: editValidUntilStory.trim() || null,
				eventStatus: editEventStatus || null,
				validFromSeq: n.validFromSeq,
				validUntilSeq: n.validUntilSeq,
				expiresAtSeq: n.expiresAtSeq,
			}),
			src,
		);
		editingId = null;
		await reloadAfterChange();
	}

	async function undoEdit(n: MemoryNode) {
		await call(commands.undoMemoryGraphNode(n.id, n.rev), src);
		await reloadAfterChange();
	}

	async function togglePin(n: MemoryNode) {
		await call(commands.setMemoryGraphFlags(n.id, n.rev, !n.pinned, null), src);
		await reloadAfterChange();
	}

	async function toggleLock(n: MemoryNode) {
		await call(commands.setMemoryGraphFlags(n.id, n.rev, null, !n.locked), src);
		await reloadAfterChange();
	}

	async function setPromotion(n: MemoryNode, target: PromotionState) {
		await call(commands.setMemoryGraphPromotion(n.id, n.rev, target), src);
		await reloadAfterChange();
	}

	async function dismissStale(n: MemoryNode) {
		await call(commands.clearMemoryGraphStale(n.id), src);
		await reloadAfterChange();
	}

	async function removeNode(n: MemoryNode) {
		await call(commands.tombstoneMemoryGraphNode(n.id, n.rev), src);
		await reloadAfterChange();
	}

	async function restoreNode(n: MemoryNode) {
		try {
			await call(commands.restoreMemoryGraphNode(n.id, n.rev, false), { ...src, silent: true });
			await reloadAfterChange();
		} catch (e) {
			const msg = e instanceof Error ? e.message : String(e);
			if (msg.includes("DedupeConflict")) {
				const ok = await confirmAction({
					title: $_("extraTools.mgRestoreConflictTitle"),
					message: $_("extraTools.mgRestoreConflictMsg"),
					confirmLabel: $_("extraTools.mgRestoreConflictConfirm"),
				});
				if (ok) {
					await call(commands.restoreMemoryGraphNode(n.id, n.rev, true), src);
					await reloadAfterChange();
				}
			} else {
				toasts.error(msg);
			}
		}
	}

	async function reactivateNode(n: MemoryNode) {
		try {
			await call(commands.reactivateMemoryGraphNode(n.id, n.rev, false), { ...src, silent: true });
			await reloadAfterChange();
		} catch (e) {
			const msg = e instanceof Error ? e.message : String(e);
			if (msg.includes("DedupeConflict")) {
				const ok = await confirmAction({
					title: $_("extraTools.mgRestoreConflictTitle"),
					message: $_("extraTools.mgRestoreConflictMsg"),
					confirmLabel: $_("extraTools.mgRestoreConflictConfirm"),
				});
				if (ok) {
					await call(commands.reactivateMemoryGraphNode(n.id, n.rev, true), src);
					await reloadAfterChange();
				}
			} else {
				toasts.error(msg);
			}
		}
	}

	async function toggleHistory(n: MemoryNode) {
		if (historyNodeId === n.id) {
			historyNodeId = null;
			revisions = [];
			return;
		}
		historyNodeId = n.id;
		loadingHistory = true;
		try {
			revisions = await call(commands.listMemoryGraphRevisions(n.id), { ...src, silent: true }).catch(() => [] as MemoryNodeRevision[]);
		} finally {
			loadingHistory = false;
		}
	}

	async function revertToRevision(n: MemoryNode, targetRev: number) {
		await call(commands.revertMemoryGraphNode(n.id, n.rev, targetRev), src);
		historyNodeId = null;
		revisions = [];
		await reloadAfterChange();
	}

	function revContentPreview(rev: MemoryNodeRevision): string {
		try {
			const parsed = JSON.parse(rev.afterJson) as { content?: string };
			return parsed.content ?? "";
		} catch {
			return "";
		}
	}

	async function acceptProposal(id: string) {
		await call(commands.acceptMemoryGraphProposal(id), src);
		await reloadAfterChange();
	}

	async function rejectProposal(id: string) {
		await call(commands.rejectMemoryGraphProposal(id), src);
		await reloadAfterChange();
	}

	// 카드 '더 보기' 메뉴: 자주 안 쓰는 동작 (잠금·공유·이력·되돌리기·삭제)
	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	let menuNode = $state<MemoryNode | null>(null);
	function openMenu(n: MemoryNode, e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menuNode = n;
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}
	const menuItems = $derived.by<MenuItem[]>(() => {
		const n = menuNode;
		if (!n) return [];
		const superseded = n.lifecycle === "superseded";
		return [
			{ label: n.locked ? $_("extraTools.mgUnlockAria") : $_("extraTools.mgLockAria"), icon: n.locked ? LockOpen : Lock, onselect: () => void toggleLock(n) },
			{ label: $_("extraTools.mgHistoryAria"), icon: History, onselect: () => void toggleHistory(n) },
			{ label: $_("extraTools.mgUndoAria"), icon: Undo2, visible: !!n.prevContent, onselect: () => void undoEdit(n) },
			{ label: $_("extraTools.mgReactivateBtn"), icon: RotateCcw, visible: superseded, separator: true, onselect: () => void reactivateNode(n) },
			{ label: $_("extraTools.mgPromoteShared"), icon: Link2, visible: !superseded && n.promotion !== "shared", separator: true, onselect: () => void setPromotion(n, "shared") },
			{
				label: $_("extraTools.mgDemote"),
				icon: Unlink2,
				visible: !superseded && (n.promotion === "shared" || n.promotion === "candidate"),
				separator: n.promotion === "shared",
				onselect: () => void setPromotion(n, "demoted"),
			},
			{ label: $_("extraTools.mgDeleteAria"), icon: Trash2, danger: true, separator: true, onselect: () => void removeNode(n) },
		];
	});

	/** 배지 대신 카드 아래 흐린 글씨로 보이는 부가 정보 (극중·현실 · 대상 · 확신 · 반복) */
	function metaOf(n: MemoryNode): string {
		const parts = [n.frame === "real" ? $_("extraTools.mgFrameReal") : $_("extraTools.mgFrameStory")];
		if (n.subjectType !== "unknown") parts.push(subjectLabel(n.subjectType));
		parts.push(confLabel(n.confidenceLevel));
		if (n.reinforceCount > 0) parts.push($_("extraTools.mgReinforceBadge", { values: { count: n.reinforceCount } }));
		return parts.join(" · ");
	}

	function fmtDate(ms: number | null | undefined): string {
		if (!ms) return "";
		try {
			return new Date(ms).toLocaleDateString();
		} catch {
			return "";
		}
	}

	function validitySpanOf(n: MemoryNode): string | null {
		const sf = n.validFromStory?.trim();
		const su = n.validUntilStory?.trim();
		if (sf || su) return `${sf || "?"} ~ ${su || $_("extraTools.mgValidPresent")}`;
		// 이야기 기억은 턴(메시지 번호), 현실 일정은 날짜 (M75)
		if (n.validUntilSeq != null || (n.validFromSeq != null && n.eventStatus)) {
			return `#${n.validFromSeq ?? "?"} ~ ${n.validUntilSeq != null ? `#${n.validUntilSeq}` : $_("extraTools.mgValidPresent")}`;
		}
		if (n.validUntilReal) return `${fmtDate(n.validFromReal) || "?"} ~ ${fmtDate(n.validUntilReal)}`;
		return null;
	}

	const typeLabel = (t: MemoryType) => {
		const map: Record<MemoryType, string> = {
			fact: $_("extraTools.mgTypeFact"),
			event: $_("extraTools.mgTypeEvent"),
			relationship: $_("extraTools.mgTypeRelationship"),
			preference: $_("extraTools.mgTypePreference"),
			promise: $_("extraTools.mgTypePromise"),
			summary: $_("extraTools.mgTypeSummary"),
		};
		return map[t];
	};

	const confLabel = (c: MemoryNode["confidenceLevel"]) => {
		const map: Record<MemoryNode["confidenceLevel"], string> = {
			user: $_("extraTools.mgConfUser"),
			explicit: $_("extraTools.mgConfExplicit"),
			implied: $_("extraTools.mgConfImplied"),
			inferred: $_("extraTools.mgConfInferred"),
		};
		return map[c];
	};

	const promoLabel = (p: PromotionState) => {
		const map: Record<PromotionState, string> = {
			local: $_("extraTools.mgPromoLocal"),
			candidate: $_("extraTools.mgPromoCandidate"),
			shared: $_("extraTools.mgPromoShared"),
			demoted: $_("extraTools.mgPromoDemoted"),
		};
		return map[p];
	};

	const proposalKindLabel = (kind: MemoryProposal["kind"]) =>
		kind === "contradicts" ? $_("extraTools.mgProposalKindContradicts") : $_("extraTools.mgProposalKindUpdates");

	const originBadgeOf = (n: MemoryNode): string | null => {
		if (n.originScope === "phone.sns") return $_("extraTools.mgOriginSns");
		if (n.conversationId && n.conversationId !== conv.id) return $_("extraTools.mgOriginPartnerShared");
		return null;
	};

	const lifecycleOptions = $derived([
		{ value: "active", label: $_("extraTools.mgLifecycleActive") },
		{ value: "superseded", label: $_("extraTools.mgLifecycleSuperseded") },
		{ value: "tombstoned", label: $_("extraTools.mgLifecycleTombstoned") },
	]);
	const frameOptions = $derived([
		{ value: "", label: $_("extraTools.mgAll") },
		{ value: "story", label: $_("extraTools.mgFrameStory") },
		{ value: "real", label: $_("extraTools.mgFrameReal") },
	]);
	const promoOptions = $derived([
		{ value: "", label: $_("extraTools.mgAll") },
		{ value: "local", label: $_("extraTools.mgPromoLocal") },
		{ value: "candidate", label: $_("extraTools.mgPromoCandidate") },
		{ value: "shared", label: $_("extraTools.mgPromoShared") },
		{ value: "demoted", label: $_("extraTools.mgPromoDemoted") },
	]);
	const newFrameOptions = $derived([
		{ value: "story", label: $_("extraTools.mgFrameStory") },
		{ value: "real", label: $_("extraTools.mgFrameReal") },
	]);
	const newTypeOptions = $derived([
		{ value: "fact", label: $_("extraTools.mgTypeFact") },
		{ value: "event", label: $_("extraTools.mgTypeEvent") },
		{ value: "relationship", label: $_("extraTools.mgTypeRelationship") },
		{ value: "preference", label: $_("extraTools.mgTypePreference") },
		{ value: "promise", label: $_("extraTools.mgTypePromise") },
		{ value: "summary", label: $_("extraTools.mgTypeSummary") },
	]);
	const statusOptions = $derived([
		{ value: "", label: $_("extraTools.mgStatusNone") },
		{ value: "ongoing", label: $_("extraTools.mgStatusOngoing") },
		{ value: "done", label: $_("extraTools.mgStatusDone") },
	]);

	const subjectOptions = $derived([
		{ value: "person", label: $_("extraTools.mgSubjectPerson") },
		{ value: "event", label: $_("extraTools.mgSubjectEvent") },
		{ value: "item", label: $_("extraTools.mgSubjectItem") },
		{ value: "place", label: $_("extraTools.mgSubjectPlace") },
		{ value: "group", label: $_("extraTools.mgSubjectGroup") },
		{ value: "concept", label: $_("extraTools.mgSubjectConcept") },
		{ value: "unknown", label: $_("extraTools.mgSubjectUnknown") },
	]);
	const subjectFilterOptions = $derived([{ value: "", label: $_("extraTools.mgAll") }, ...subjectOptions]);

	const subjectLabel = (s: MemorySubjectType) => {
		const map: Record<MemorySubjectType, string> = {
			person: $_("extraTools.mgSubjectPerson"),
			event: $_("extraTools.mgSubjectEvent"),
			item: $_("extraTools.mgSubjectItem"),
			place: $_("extraTools.mgSubjectPlace"),
			group: $_("extraTools.mgSubjectGroup"),
			concept: $_("extraTools.mgSubjectConcept"),
			unknown: $_("extraTools.mgSubjectUnknown"),
		};
		return map[s];
	};
</script>

<section class="mg-wrap">
	<div class="mg-head">
		<h4>{$_("extraTools.mgHeading")}</h4>
		<span class="mg-count">{filteredNodes.length}</span>
		<HelpTip text={$_("extraTools.mgHint")} />
		<span class="grow"></span>
		{#if onsearch}
			<IconButton size="sm" label={$_("extraTools.mgSearchBtn")} onclick={onsearch}><Search size={16} /></IconButton>
		{/if}
		{#if plugins.on("translate")}
			<IconButton size="sm" label={memoryTranslate.show ? $_("memoryStory.showOriginal") : $_("memoryStory.translateBtn")} active={memoryTranslate.show} aria-pressed={memoryTranslate.show} onclick={() => memoryTranslate.toggle()}><Languages size={16} /></IconButton>
		{/if}
		<IconButton size="sm" label={$_("extraTools.mgFilterBtn")} active={filtersOpen || filtered} onclick={() => (filtersOpen = !filtersOpen)}><ListFilter size={16} /></IconButton>
		<IconButton size="sm" label={$_("extraTools.mgBoardBtn")} onclick={() => (boardOpen = true)}><Columns3 size={16} /></IconButton>
		<IconButton size="sm" label={$_("extraTools.mgAddBtn")} active={adding} onclick={() => (adding = !adding)}><Plus size={16} /></IconButton>
	</div>

	{#if adding}
		<div class="mg-form">
			<Textarea
				bind:value={newContent}
				rows={2}
				placeholder={$_("extraTools.mgAddPlaceholder")}
				aria-label={$_("extraTools.mgAddPlaceholder")}
			/>
			<details class="mg-more" bind:open={addMoreOpen}>
				<summary>{$_("extraTools.mgAddMore")}</summary>
				<div class="mg-more-body">
					<div class="mg-row">
						<Select
							value={newFrame}
							options={newFrameOptions}
							aria-label={$_("extraTools.mgFilterFrameAria")}
							onchange={(e) => (newFrame = e.currentTarget.value as MemoryFrame)}
						/>
						<Select
							value={newType}
							options={newTypeOptions}
							aria-label={$_("extraTools.mgFilterTypeAria")}
							onchange={(e) => (newType = e.currentTarget.value as MemoryType)}
						/>
						<Select
							value={newSubjectType}
							options={subjectOptions}
							aria-label={$_("extraTools.mgFilterSubjectAria")}
							onchange={(e) => (newSubjectType = e.currentTarget.value as MemorySubjectType)}
						/>
					</div>
					<Input
						bind:value={newKeywords}
						placeholder={$_("extraTools.mgKeywordsPlaceholder")}
						aria-label={$_("extraTools.mgKeywordsPlaceholder")}
					/>
					<div class="mg-row">
						<Input
							bind:value={newValidFromStory}
							placeholder={$_("extraTools.mgValidFromPlaceholder")}
							aria-label={$_("extraTools.mgValidFromPlaceholder")}
						/>
						<Input
							bind:value={newValidUntilStory}
							placeholder={$_("extraTools.mgValidUntilPlaceholder")}
							aria-label={$_("extraTools.mgValidUntilPlaceholder")}
						/>
					</div>
				</div>
			</details>
			<div class="mg-actions">
				<Button size="sm" variant="ghost" onclick={() => (adding = false)}>{$_("extraTools.mgCancelBtn")}</Button>
				<Button size="sm" disabled={!newContent.trim()} onclick={createManual}>{$_("extraTools.mgSaveBtn")}</Button>
			</div>
		</div>
	{/if}

	{#if filtersOpen}
		<div class="mg-filters">
			<Select
				value={lifecycleFilter}
				options={lifecycleOptions}
				aria-label={$_("extraTools.mgFilterLifecycleAria")}
				onchange={(e) => (lifecycleFilter = e.currentTarget.value as NodeLifecycle)}
			/>
			<Select
				value={frameFilter}
				options={frameOptions}
				aria-label={$_("extraTools.mgFilterFrameAria")}
				onchange={(e) => (frameFilter = e.currentTarget.value as "" | MemoryFrame)}
			/>
			<Select
				value={subjectFilter}
				options={subjectFilterOptions}
				aria-label={$_("extraTools.mgFilterSubjectAria")}
				onchange={(e) => (subjectFilter = e.currentTarget.value as "" | MemorySubjectType)}
			/>
			<Select
				value={promoFilter}
				options={promoOptions}
				aria-label={$_("extraTools.mgFilterPromoAria")}
				onchange={(e) => (promoFilter = e.currentTarget.value as "" | PromotionState)}
			/>
		</div>
		<label class="mg-check">
			<input type="checkbox" bind:checked={staleOnly} />
			<span>{$_("extraTools.mgStaleOnly")}</span>
		</label>
	{/if}

	{#if !loading && filteredNodes.length === 0}
		<p class="faint">{$_("extraTools.mgEmpty")}</p>
	{:else}
		<ul class="mg-list" bind:this={listEl}>
			{#each filteredNodes as n (n.id)}
				{@const nodeProps = proposalsByTarget.get(n.id) ?? []}
				{@const originBadge = originBadgeOf(n)}
				{@const validSpan = validitySpanOf(n)}
				<li class="mg-card" class:pinned={n.pinned} class:highlighted={highlightedId === n.id} data-node-id={n.id}>
					<div class="mg-badges">
						<Badge>{typeLabel(n.type)}</Badge>
						{#if n.eventStatus}
							<Badge tone={n.eventStatus === "ongoing" ? "info" : "success"}>
								{n.eventStatus === "ongoing" ? $_("extraTools.mgStatusOngoing") : $_("extraTools.mgStatusDone")}
							</Badge>
						{/if}
						<Badge tone={n.promotion === "shared" ? "accent" : n.promotion === "candidate" ? "warning" : "neutral"}>
							{promoLabel(n.promotion)}
						</Badge>
						{#if originBadge}
							<Badge tone="accent">{originBadge}</Badge>
						{/if}
						{#if n.locked}
							<span class="mg-flag" title={$_("extraTools.mgLockAria")}><Lock size={12} /></span>
						{/if}
						{#if n.sourceStale}
							<Badge tone="warning">{$_("extraTools.mgStaleBadge")}</Badge>
							<button type="button" class="mg-link-btn" onclick={() => dismissStale(n)}>
								{$_("extraTools.mgDismissStale")}
							</button>
						{/if}
					</div>

					{#if editingId === n.id}
						<div class="mg-edit">
							<Select
								value={editSubjectType}
								options={subjectOptions}
								aria-label={$_("extraTools.mgFilterSubjectAria")}
								onchange={(e) => (editSubjectType = e.currentTarget.value as MemorySubjectType)}
							/>
							<Textarea bind:value={editContent} rows={2} aria-label={$_("extraTools.mgEditAria")} />
							<Input
								bind:value={editKeywords}
								placeholder={$_("extraTools.mgKeywordsPlaceholder")}
								aria-label={$_("extraTools.mgKeywordsPlaceholder")}
							/>
							<div class="mg-row">
								<Input
									bind:value={editValidFromStory}
									placeholder={$_("extraTools.mgValidFromPlaceholder")}
									aria-label={$_("extraTools.mgValidFromPlaceholder")}
								/>
								<Input
									bind:value={editValidUntilStory}
									placeholder={$_("extraTools.mgValidUntilPlaceholder")}
									aria-label={$_("extraTools.mgValidUntilPlaceholder")}
								/>
							</div>
							<Select
								value={editEventStatus}
								options={statusOptions}
								aria-label={$_("extraTools.mgStatusAria")}
								onchange={(e) => (editEventStatus = e.currentTarget.value as EventStatus | "")}
							/>
							<div class="mg-actions">
								<Button size="sm" variant="ghost" onclick={() => (editingId = null)}>{$_("extraTools.mgCancelBtn")}</Button>
								<Button size="sm" disabled={!editContent.trim()} onclick={() => saveEdit(n)}>{$_("extraTools.mgSaveBtn")}</Button>
							</div>
						</div>
					{:else}
						<p class="mg-content">{memoryTranslate.text(n.content)}</p>
						<div class="mg-time-row">
							<span>{metaOf(n)}</span>
							{#if validSpan}
								<span>{$_("extraTools.mgValidSpan", { values: { span: validSpan } })}</span>
							{/if}
							<span>{$_("extraTools.mgRecordedAt", { values: { date: fmtDate(n.createdAt) } })}</span>
						</div>
					{/if}

					{#if n.sourceRefs.length > 0}
						<div class="mg-sources">
							{#each n.sourceRefs as sr, i (i)}
								{#if sr.kind === "message"}
									<button type="button" class="mg-source-chip" onclick={() => onopen(sr.conversationId, sr.id)}>
										<ArrowUpRight size={12} />{$_("extraTools.mgJumpSource", { values: { seq: sr.seq } })}
									</button>
								{/if}
							{/each}
						</div>
					{/if}

					<div class="mg-toolbar">
						{#if n.lifecycle !== "tombstoned"}
							<IconButton size="sm" label={n.pinned ? $_("extraTools.mgUnpinAria") : $_("extraTools.mgPinAria")} active={n.pinned} onclick={() => togglePin(n)}>
								{#if n.pinned}<PinOff size={14} />{:else}<Pin size={14} />{/if}
							</IconButton>
							<IconButton size="sm" label={$_("extraTools.mgEditAria")} onclick={() => beginEdit(n)}>
								<Pencil size={14} />
							</IconButton>
							<span class="grow"></span>
							<IconButton size="sm" label={$_("extraTools.mgMoreAria")} onclick={(e: MouseEvent) => openMenu(n, e)}>
								<Ellipsis size={14} />
							</IconButton>
						{:else}
							<span class="grow"></span>
							<Button size="sm" variant="ghost" onclick={() => restoreNode(n)}>
								<RotateCcw size={14} />{$_("extraTools.mgRestoreBtn")}
							</Button>
						{/if}
					</div>

					{#if historyNodeId === n.id}
						<div class="mg-history">
							{#if loadingHistory}
								<p class="faint">{$_("extraTools.mgLoading")}</p>
							{:else if revisions.length === 0}
								<p class="faint">{$_("extraTools.mgHistoryEmpty")}</p>
							{:else}
								{#each [...revisions].reverse() as r (r.id)}
									{@const preview = revContentPreview(r)}
									<div class="mg-rev-row">
										<div class="mg-rev-meta">
											<span>{$_("extraTools.mgRevLabel", { values: { rev: r.rev } })} · {r.eventKind}</span>
											{#if r.rev !== n.rev && preview && n.lifecycle !== "tombstoned"}
												<button type="button" class="mg-link-btn" onclick={() => revertToRevision(n, r.rev)}>
													{$_("extraTools.mgRevertBtn")}
												</button>
											{/if}
										</div>
										{#if preview}<p class="mg-rev-text">{preview}</p>{/if}
									</div>
								{/each}
							{/if}
						</div>
					{/if}

					{#if nodeProps.length > 0}
						<div class="mg-proposals">
							{#each nodeProps as p (p.id)}
								<div class="mg-prop">
									<div class="mg-prop-head">{$_("extraTools.mgProposalLabel", { values: { kind: proposalKindLabel(p.kind) } })}</div>
									{#if p.proposedSubjectType}
										<div class="mg-prop-head">{$_("extraTools.mgProposalSubject", { values: { subject: subjectLabel(p.proposedSubjectType) } })}</div>
									{/if}
									<p class="mg-prop-text">{p.proposedContent}</p>
									<div class="mg-actions">
										<Button size="sm" variant="ghost" onclick={() => rejectProposal(p.id)}>
											<X size={13} />{$_("extraTools.mgProposalReject")}
										</Button>
										<Button size="sm" onclick={() => acceptProposal(p.id)}>
											<Check size={13} />{$_("extraTools.mgProposalAccept")}
										</Button>
									</div>
								</div>
							{/each}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>

<ContextMenu
	at={menu}
	items={menuItems}
	onclose={() => {
		menu = null;
		menuNode = null;
	}}
/>

{#if boardOpen}
	<MemoryBoard
		conversationId={conv.id}
		{proposals}
		onchanged={reloadAfterChange}
		{onopen}
		onclose={() => (boardOpen = false)}
	/>
{/if}

<style>
	.mg-wrap {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.mg-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.mg-head h4 {
		margin: 0;
	}
	.mg-count {
		font-size: var(--text-xs);
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.grow {
		flex: 1;
	}
	.mg-check {
		display: inline-flex;
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
		cursor: pointer;
	}
	.mg-filters {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--space-1);
	}
	.mg-form,
	.mg-edit {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2);
		border-radius: var(--radius-md);
		background: var(--surface-2);
	}
	.mg-row {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-2);
	}
	.mg-actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
	.mg-list {
		margin: 0;
		padding: 0;
		list-style: none;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.mg-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		background: var(--surface-2);
		border: 1px solid var(--border);
		transition: border-color var(--duration-fast) var(--ease), box-shadow var(--duration-fast) var(--ease);
	}
	.mg-card.pinned {
		border-color: var(--accent);
	}
	.mg-card.highlighted {
		border-color: var(--focus-ring);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--accent) 35%, transparent);
	}
	.mg-badges {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-1);
	}
	.mg-content {
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text);
		white-space: pre-wrap;
		word-break: break-word;
	}
	.mg-time-row {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.mg-sources {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.mg-source-chip {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 2px var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface);
		color: var(--text-muted);
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.mg-source-chip:hover {
		color: var(--text);
		border-color: var(--accent);
	}
	.mg-toolbar {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		flex-wrap: wrap;
	}
	.mg-flag {
		display: inline-flex;
		align-items: center;
		color: var(--text-faint);
	}
	.mg-more summary {
		cursor: pointer;
		font-size: var(--text-xs);
		color: var(--text-muted);
		user-select: none;
	}
	.mg-more-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding-top: var(--space-1);
	}
	.mg-link-btn {
		border: none;
		background: transparent;
		color: var(--accent);
		font-size: var(--text-xs);
		cursor: pointer;
		padding: 2px var(--space-1);
	}
	.mg-link-btn:hover {
		text-decoration: underline;
	}
	.mg-history {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding-top: var(--space-2);
		border-top: 1px solid var(--border);
	}
	.mg-rev-row {
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding: var(--space-1) var(--space-2);
		border-radius: var(--radius-xs);
		background: var(--surface);
	}
	.mg-rev-meta {
		display: flex;
		align-items: center;
		justify-content: space-between;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.mg-rev-text {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text);
	}
	.mg-proposals {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding-top: var(--space-1);
		border-top: 1px dashed var(--border);
	}
	.mg-prop {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		padding: var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--surface);
	}
	.mg-prop-head {
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--warning);
	}
	.mg-prop-text {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text);
	}
	.faint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
</style>
