<script lang="ts">
	import { _ } from "svelte-i18n";
	import { HelpTip } from "$shared/ui";
	// 컨텍스트 사용량 막대: 시스템(규칙·캐릭터·월드인포·노트) / 대화 기록 / 응답 몫 / 남은 칸 + 예상 비용·캐싱 상태
	import type { ContextUsage, ModelPriceInfo } from "$ipc/bindings";
	import { evaluateContextCache, summarizeCacheTurns } from "./contextCache";
	import CacheHistory from "./CacheHistory.svelte";

	let {
		usage,
		basis = "current",
		model = null,
		apiFormat = null,
		baseUrl = null,
		price = undefined,
		draftTokens = 0,
		onopenhit,
		onopennode,
		onopenmemory,
		}: {
		usage: ContextUsage | null;
		basis?: "current" | "last";
		model?: string | null;
		apiFormat?: string | null;
		baseUrl?: string | null;
		/** undefined = 조회 전/생략, null = 단가 없음 */
		price?: ModelPriceInfo | null;
		/** 입력칸에 작성 중인 글의 추정 토큰 */
		draftTokens?: number;
		/** 회상한 대화로 가기 (3-C-5-2). 없으면 이름만 */
		onopenhit?: (conversationId: string, messageId: string) => void;
		/** 회상한 기억 그래프 노드로 점프 (5-P-10) */
		onopennode?: (nodeId: string) => void;
		/** 메모리 탭 열기 (요약 안 된 대화가 빠졌을 때 요약하러 가기, M79) */
		onopenmemory?: () => void;
	} = $props();
	const hasSystemParts = $derived(
		Boolean(usage?.system && (usage.systemParts.worldInfo || usage.systemParts.plugins)),
	);
	const n = (v: number) => v.toLocaleString();
	function fmtUsd(v: number): string {
		if (v <= 0) return "$0";
		if (v < 0.0001) return "< $0.0001";
		if (v < 0.01) return `$${v.toFixed(4)}`;
		if (v < 1) return `$${v.toFixed(3)}`;
		return `$${v.toFixed(2)}`;
	}
	/** 메모리 회상을 건너뛴 이유 (백엔드 service/memory/recall.rs의 코드) */
	const RECALL_REASON = $derived<Record<string, string>>({
		short: $_("contextMeter.recall.short"),
		no_index: $_("contextMeter.recall.no_index"),
		other_model: $_("contextMeter.recall.other_model"),
		no_candidates: $_("contextMeter.recall.no_candidates"),
		no_relevant: $_("contextMeter.recall.no_relevant"),
		timeout: $_("contextMeter.recall.timeout"),
		budget: $_("contextMeter.recall.budget"),
		cancelled: $_("contextMeter.recall.cancelled"),
		error: $_("contextMeter.recall.error"),
		regenerate: $_("contextMeter.recall.regenerate"),
		ineligible: $_("contextMeter.recall.ineligible"),
	});
	const pct = (v: number) => (usage && usage.limit ? `${Math.min(100, (v / usage.limit) * 100)}%` : "0%");
	const total = $derived(usage?.used != null ? usage.used + usage.reserved : 0);
	const ratio = $derived(usage && usage.limit ? total / usage.limit : 0);
	// 늘 떠 있지 않아도 되는 안내는 ? 툴팁 하나로 (M48-5): 회상 건너뜀 이유, 한도 가까움
	const quietNotes = $derived.by(() => {
		const out: string[] = [];
		const skipped = (r: { status: string; reason?: string | null } | null | undefined, key: string) => {
			if (r && r.status !== "used") out.push($_(key, { values: { reason: RECALL_REASON[r.reason ?? ""] ?? r.reason ?? "" } }));
		};
		skipped(usage?.memoryGraphRecall, "contextMeter.memoryGraphSkipped");
		skipped(usage?.memoryRecall, "contextMeter.memorySkipped");
		if (usage && !(usage.limit && ratio > 1) && ratio >= 0.8) out.push($_("contextMeter.nearLimitNote"));
		return out;
	});
	const tone = $derived(ratio >= 0.95 ? "danger" : ratio >= 0.8 ? "warn" : "ok");

	const inputTokens = $derived(usage?.used != null ? usage.used + Math.max(0, draftTokens) : 0);
	const outputTokens = $derived(usage?.reserved ?? 0);
	const inputRate = $derived(price?.input ?? 0);
	const outputRate = $derived(price?.output ?? 0);
	const inputCost = $derived(price ? (inputTokens * inputRate) / 1_000_000 : 0);
	const maxOutputCost = $derived(price ? (outputTokens * outputRate) / 1_000_000 : 0);
	const maxTotalCost = $derived(inputCost + maxOutputCost);

	// 캐시 수명이 지나면 초록 → 빨강으로 바뀌게 시계를 돌린다 (캐시를 쓴 응답이 있을 때만)
	let now = $state(Date.now());
	$effect(() => {
		if (!usage?.cache?.lastResponseAt || !usage.cache.lastCachedTokens) return;
		now = Date.now();
		const id = setInterval(() => (now = Date.now()), 30_000);
		return () => clearInterval(id);
	});
	const cacheInfo = $derived(
		evaluateContextCache({
			usage,
			model,
			apiFormat,
			baseUrl,
			t: $_,
			now,
		}),
	);

	const cacheHist = $derived(summarizeCacheTurns(usage?.cache?.recent));

	let btnEl = $state<HTMLButtonElement | null>(null);
	let hovering = $state(false);
	let focused = $state(false);
	let pinned = $state(false);
	const tipOpen = $derived(hovering || focused || pinned);
	let tipStyle = $state({ left: 8, width: 260, top: null as number | null, bottom: null as number | null });

	function portal(node: HTMLElement) {
		document.body.appendChild(node);
		return { destroy: () => node.remove() };
	}

	function placeTip() {
		if (!btnEl || typeof window === "undefined") return;
		const r = btnEl.getBoundingClientRect();
		const margin = 8;
		const width = Math.min(280, Math.max(180, window.innerWidth - margin * 2));
		const center = r.left + r.width / 2 - width / 2;
		const left = Math.max(margin, Math.min(center, window.innerWidth - width - margin));
		if (r.top >= 150) {
			tipStyle = { left, width, top: null, bottom: window.innerHeight - r.top + 8 };
		} else {
			tipStyle = { left, width, top: r.bottom + 8, bottom: null };
		}
	}

	$effect(() => {
		if (!tipOpen) return;
		void cacheInfo;
		placeTip();
	});

	const tipId = $props.id();
</script>

<svelte:window
	onresize={() => tipOpen && placeTip()}
	onscrollcapture={() => tipOpen && placeTip()}
	onpointerdown={(e) => {
		if (pinned && btnEl && !btnEl.contains(e.target as Node)) pinned = false;
	}}
	onkeydown={(e) => {
		if (e.key === "Escape" && (pinned || focused)) {
			pinned = false;
			focused = false;
		}
	}}
/>

<div class="meter" aria-label={$_("contextMeter.aria")}>
	{#if !usage}
		<p class="faint">{$_("contextMeter.loading")}</p>
	{:else if usage.used == null}
		<div class="bar"><i class="reserved" style:width={pct(usage.reserved)}></i></div>
		<p class="faint">{basis === "last" ? $_("contextMeter.notSentYet") : ""}{$_("contextMeter.limitLabel", { values: { val: usage.limit ? $_("contextMeter.tokensUnit", { values: { count: n(usage.limit) } }) : $_("contextMeter.unlimited") } })}</p>
	{:else}
		<div class="nums">
			<b class={tone}>{n(total)}</b><span>/ {usage.limit ? $_("contextMeter.tokensUnit", { values: { count: n(usage.limit) } }) : $_("contextMeter.unlimited")}</span><em>{Math.round(ratio * 100)}%</em>
		</div>
		<div class="bar" role="img" aria-label={$_("contextMeter.barAria", { values: { system: usage.system, history: usage.history, reserved: usage.reserved, limit: usage.limit } })}>
			{#if hasSystemParts}
				{#if usage.systemParts.base}<i class="part-base" style:width={pct(usage.systemParts.base)}></i>{/if}
				{#if usage.systemParts.worldInfo}<i class="part-world" style:width={pct(usage.systemParts.worldInfo)}></i>{/if}
				{#if usage.systemParts.plugins}<i class="part-plugins" style:width={pct(usage.systemParts.plugins)}></i>{/if}
			{:else}
				<i class="system" style:width={pct(usage.system)}></i>
			{/if}
			<i class="history" style:width={pct(usage.history)}></i>
			<i class="reserved" style:width={pct(usage.reserved)}></i>
		</div>
		<ul class="legend">
			{#if hasSystemParts}
				{#if usage.systemParts.base}
					<li><span class="dot part-base"></span>{$_("contextMeter.partBase", { values: { count: n(usage.systemParts.base) } })}</li>
				{/if}
				{#if usage.systemParts.worldInfo}
					<li><span class="dot part-world"></span>{$_("contextMeter.partWorldInfo", { values: { count: n(usage.systemParts.worldInfo) } })}</li>
				{/if}
				{#if usage.systemParts.plugins}
					<li><span class="dot part-plugins"></span>{$_("contextMeter.partPlugins", { values: { count: n(usage.systemParts.plugins) } })}</li>
				{/if}
			{:else}
				<li><span class="dot system"></span>{$_("contextMeter.legendSystem", { values: { count: n(usage.system) } })}</li>
			{/if}
			<li><span class="dot history"></span>{$_("contextMeter.legendHistory", { values: { count: n(usage.history) } })} <small>{$_("contextMeter.legendMsgs", { values: { count: usage.historyCount } })}</small></li>
			{#if usage.reserved}<li><span class="dot reserved"></span>{$_("contextMeter.legendReserved", { values: { count: n(usage.reserved) } })}</li>{/if}
		</ul>
		{#if usage.plugins?.length}
			<!-- 커뮤니티 플러그인이 더한 블록 (6-D-5) -->
			<p class="faint small plugins">{$_("contextMeter.addedByPlugins", { values: { items: usage.plugins.map((p) => `${p.name} ${n(p.tokens)}`).join(" · ") } })} <small>({basis === "last" ? $_("contextMeter.inSystem") : $_("contextMeter.lastReply")})</small></p>
		{/if}
		{#if usage.summary}
			<p class="faint small plugins">{$_("contextMeter.summaryLine", { values: { tokens: n(usage.summary.tokens) } })} <small>{$_("contextMeter.summaryCovered", { values: { count: usage.summary.coveredCount } })}</small></p>
		{/if}
		{#if usage.memorySummary}
			<!-- 고급 기억: 요약돼 history에서 뺀 원문 (plans/memory-merge-plan.md P4) -->
			<p class="faint small plugins">{$_("contextMeter.storyLine", { values: { tokens: n(usage.memorySummary.tokens) } })} <small>{$_("contextMeter.storyExcluded", { values: { count: usage.memorySummary.excluded } })}</small></p>
		{/if}
		{#if usage.unsummarizedDropped > 0}
		<!-- 요약이 켜졌는데 예산 때문에 요약 안 된 대화가 빠짐: 원문도 요약도 들어가지 않는다 (M79) -->
		<p class="small plugins warn">
			{$_("contextMeter.unsummarizedDropped", { values: { count: usage.unsummarizedDropped } })}
			{#if onopenmemory}<button type="button" class="hit" onclick={() => onopenmemory()}>{$_("contextMeter.unsummarizedOpen")}</button>{/if}
		</p>
		{/if}
		{#if usage.memoryGraphRecall}
		<!-- 기억 그래프 동적 회상 (5-P-3) -->
			{#if usage.memoryGraphRecall.status === "used"}
				<p class="faint small plugins">
					{$_("contextMeter.memoryGraphRecalledLabel")}
					{#each usage.memoryGraphRecall.hits as h, i (h.nodeId)}
						{#if i > 0}·{/if}
						{#if onopennode}
							<button type="button" class="hit" title={h.content} onclick={() => onopennode(h.nodeId)}>
								{h.content.length > 24 ? `${h.content.slice(0, 24)}…` : h.content}
							</button>
						{:else}
							<span title={h.content}>{h.content.length > 24 ? `${h.content.slice(0, 24)}…` : h.content}</span>
						{/if}
						{#if h.via === "1hop"}<small>(1-hop)</small>{/if}
						{#if h.quote}
							<!-- 근거 원문 인용 (P7): 누르면 원문 메시지로 -->
							{#if onopenhit && h.quoteConversationId && h.quoteMessageId}
								<button type="button" class="hit quote" title={$_("contextMeter.openQuoteAria")} onclick={() => onopenhit(h.quoteConversationId!, h.quoteMessageId!)}>“{h.quote.length > 30 ? `${h.quote.slice(0, 30)}…` : h.quote}”</button>
							{:else}
								<small class="quote">“{h.quote.length > 30 ? `${h.quote.slice(0, 30)}…` : h.quote}”</small>
							{/if}
						{/if}
					{/each}
					<small>({basis === "last" ? $_("contextMeter.inChat") : $_("contextMeter.lastReply")} · {$_("contextMeter.totalTokens", { values: { count: n(usage.memoryGraphRecall.tokens) } })})</small>
				</p>
			{/if}
		{/if}
		{#if usage.memoryRecall}
			<!-- 자동 회상 (3-C-5): 지난 대화에서 가져온 글 -->
			{#if usage.memoryRecall.status === "used"}
				<p class="faint small plugins">
					{$_("contextMeter.memoryRecalledLabel")}
					{#each usage.memoryRecall.hits as h, i (h.conversationId + h.firstMessageId)}
						{#if i > 0}·{/if}
						{#if onopenhit}
							<button type="button" class="hit" title={$_("contextMeter.openRecalledAria")} onclick={() => onopenhit(h.conversationId, h.firstMessageId)}>{h.conversationTitle || $_("contextMeter.untitled")}</button>
						{:else}{h.conversationTitle || $_("contextMeter.untitled")}{/if}
						{n(h.tokens)}
					{/each}
					<small>({basis === "last" ? $_("contextMeter.inChat") : $_("contextMeter.lastReply")} · {$_("contextMeter.totalTokens", { values: { count: n(usage.memoryRecall.tokens) } })})</small>
				</p>
			{/if}
		{/if}
		{#if usage.limit && ratio > 1}
			<p class="note">{$_("contextMeter.overLimitNote")}</p>
		{/if}
	{/if}
	<p class="faint small basis">{basis === "last" ? $_("contextMeter.basisLast") : $_("contextMeter.basisCurrent")}{usage?.presetName ? $_("contextMeter.presetSuffix", { values: { name: usage.presetName } }) : ""}{#if quietNotes.length}<HelpTip text={quietNotes.join(" · ")} />{/if}</p>
	{#if usage}
		<div class="cost" aria-label={$_("contextMeter.costAria")}>
			<div class="cost-head">
				<span class="cost-title">
					<span>{$_("contextMeter.costAria")}{#if usage.used != null && model && price} <small>{$_("contextMeter.costPerRun")}</small>{/if}</span>
					<button
						type="button"
						class="cache-btn"
						data-state={cacheInfo.state}
						aria-label={`${$_("contextMeter.cacheAria")}: ${cacheInfo.title}`}
						aria-describedby={tipOpen ? tipId : undefined}
						aria-expanded={tipOpen}
						bind:this={btnEl}
						onmouseenter={() => {
							hovering = true;
							placeTip();
						}}
						onmouseleave={() => (hovering = false)}
						onfocus={() => {
							focused = true;
							placeTip();
						}}
						onblur={() => (focused = false)}
						onclick={() => {
							pinned = !pinned;
							if (pinned) placeTip();
						}}
					>
						<span class="cache-dot" aria-hidden="true"></span>
					</button>
				</span>
				{#if usage.used == null}
					<span class="faint small">—</span>
				{:else if !model}
					<span class="faint small">{$_("contextMeter.noModel")}</span>
				{:else if price}
					<b>
						{fmtUsd(inputCost)}{#if outputTokens > 0 && outputRate > 0} ~ {fmtUsd(maxTotalCost)}{/if}
					</b>
				{:else if price === null}
					<span class="faint small">{$_("contextMeter.noPrice")}</span>
				{:else}
					<span class="faint small">…</span>
				{/if}
			</div>
			{#if usage.used != null && model}
				{#if price}
					<p class="faint small">
						{$_("contextMeter.costInput", { values: { tokens: n(inputTokens), cost: fmtUsd(inputCost) } })}{#if outputTokens > 0 && outputRate > 0}{$_("contextMeter.costOutput", { values: { tokens: n(outputTokens), cost: fmtUsd(maxOutputCost) } })}{/if}
					</p>
					<p class="faint small">
						{model} · ${inputRate}/${outputRate} / 1M{price.builtin ? $_("contextMeter.priceBuiltin") : $_("contextMeter.priceCustom")}
					</p>
				{:else if price === null}
					<p class="faint small">{$_("contextMeter.noPriceDesc", { values: { model } })}</p>
				{/if}
			{/if}
			{#if cacheHist.turns.length}
				<CacheHistory summary={cacheHist} />
			{/if}
		</div>
	{/if}
</div>

{#if tipOpen}
	<div
		use:portal
		id={tipId}
		role="tooltip"
		class="cache-tip"
		data-state={cacheInfo.state}
		style:left="{tipStyle.left}px"
		style:width="{tipStyle.width}px"
		style:top={tipStyle.top != null ? `${tipStyle.top}px` : undefined}
		style:bottom={tipStyle.bottom != null ? `${tipStyle.bottom}px` : undefined}
	>
		<div class="cache-tip-head">
			<span class="cache-dot" data-state={cacheInfo.state} aria-hidden="true"></span>
			<b>{cacheInfo.title}</b>
			{#if cacheInfo.kind}<span class="cache-kind">{cacheInfo.kind}</span>{/if}
		</div>
		<ul class="cache-tip-list">
			{#each cacheInfo.reasons as reason, i (i)}
				<li>{reason}</li>
			{/each}
		</ul>
	</div>
{/if}

<style>
	.meter {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.nums {
		display: flex;
		align-items: baseline;
		gap: var(--space-1);
	}
	.nums b {
		font-size: var(--text-lg);
		font-variant-numeric: tabular-nums;
	}
	.nums span {
		color: var(--text-muted);
	}
	.nums em {
		margin-left: auto;
		font-style: normal;
		color: var(--text-muted);
		font-variant-numeric: tabular-nums;
	}
	.warn {
		color: var(--warning, #c98a1b);
	}
	.danger {
		color: var(--danger, #d9534f);
	}
	.bar {
		display: flex;
		height: 8px;
		border-radius: 4px;
		background: var(--bg-sunken);
		overflow: hidden;
	}
	.bar i {
		display: block;
		height: 100%;
	}
	.system {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.part-base {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.part-world {
		background: var(--info, #3b82f6);
	}
	.part-plugins {
		background: var(--warning, #c98a1b);
	}
	.history {
		background: var(--accent);
	}
	.reserved {
		background: repeating-linear-gradient(135deg, var(--border-strong) 0 3px, transparent 3px 6px);
	}
	.history {
		background: var(--accent);
	}
	.reserved {
		background: repeating-linear-gradient(135deg, var(--border-strong) 0 3px, transparent 3px 6px);
	}
	.legend {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 2px var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.legend li {
		display: flex;
		align-items: center;
		gap: 5px;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 2px;
	}
	.dot.system {
		background: color-mix(in oklab, var(--accent) 55%, var(--text-faint));
	}
	.dot.part-base {
		background: color-mix(in oklab, var(--accent) 65%, var(--text-faint));
	}
	.dot.part-world {
		background: var(--info);
	}
	.dot.part-plugins {
		background: var(--warning);
	}
	.dot.history {
		background: var(--accent);
	}
	.dot.reserved {
		background: repeating-linear-gradient(135deg, var(--border-strong) 0 3px, transparent 3px 6px);
	}
	.note {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	p {
		margin: 0;
	}
	.small {
		font-size: var(--text-xs);
	}
	.cost {
		display: flex;
		flex-direction: column;
		gap: 2px;
		margin-top: var(--space-1);
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	.cost-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.cost-title {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.cost-head b {
		font-size: var(--text-sm);
		color: var(--text);
		font-variant-numeric: tabular-nums;
	}
	.cache-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 18px;
		height: 18px;
		padding: 0;
		border: none;
		border-radius: 999px;
		background: transparent;
		cursor: help;
		flex-shrink: 0;
	}
	.cache-btn:hover,
	.cache-btn:focus-visible {
		background: var(--surface-hover);
		outline: none;
	}
	.cache-btn:focus-visible {
		box-shadow: 0 0 0 2px var(--accent);
	}
	.cache-dot {
		width: 9px;
		height: 9px;
		border-radius: 999px;
		background: var(--text-faint, #8b8f99);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--text-faint, #8b8f99) 24%, transparent);
		transition: background 150ms ease, box-shadow 150ms ease;
	}
	.cache-btn[data-state="active"] .cache-dot,
	.cache-dot[data-state="active"] {
		background: var(--success, #22c55e);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--success, #22c55e) 28%, transparent);
	}
	.cache-btn[data-state="broken"] .cache-dot,
	.cache-dot[data-state="broken"] {
		background: var(--danger, #ef4444);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--danger, #ef4444) 28%, transparent);
	}
	.cache-tip {
		position: fixed;
		z-index: 1200;
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-solid, var(--surface));
		color: var(--text);
		box-shadow: var(--shadow-lg);
		font-size: var(--text-xs);
		line-height: 1.45;
		pointer-events: none;
	}
	.cache-tip-head {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.cache-tip-head b {
		font-size: var(--text-xs);
		font-weight: 600;
	}
	.cache-kind {
		margin-left: auto;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.cache-tip-list {
		margin: 0;
		padding-left: 14px;
		display: flex;
		flex-direction: column;
		gap: 3px;
		color: var(--text-muted);
	}
	.quote {
		font-style: italic;
	}
	.hit {
		padding: 0;
		border: 0;
		background: none;
		color: var(--accent-text);
		font: inherit;
		text-decoration: underline;
		cursor: pointer;
	}
</style>
