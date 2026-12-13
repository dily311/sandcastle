<script lang="ts">
	// 목록 화면(캐릭터·게임·로어북·이미지) 공통 도구 줄: 찾기 · 거르기 · 정렬 · 여러 개 삭제 + 주 동작(children)
	import type { Snippet } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowUpDown, Check, Filter, ListChecks, RotateCcw, Search, SlidersHorizontal, X } from "@lucide/svelte";
	import { layout } from "$app/layout.svelte";
	import IconButton from "./IconButton.svelte";
	import Input from "./Input.svelte";
	import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";

	export interface ListOption {
		value: string;
		label: string;
	}
	interface Props {
		query?: string;
		/** 찾기 칸 안내 */
		placeholder?: string;
		filters?: ListOption[];
		filter?: string;
		/** 다중 체크박스 필터 모드: selectedFilters 배열을 넘기면 체크박스로 여러 필터를 동시 선택한다 */
		multiFilter?: boolean;
		selectedFilters?: string[];
		sorts?: ListOption[];
		sort?: string;
		/** 여러 개 선택 모드 (선택한 것을 지우거나 태그를 닮). canSelect가 없으면 버튼을 숨김 */
		selecting?: boolean;
		canSelect?: boolean;
		children?: Snippet;
	}
	let {
		query = $bindable(""),
		placeholder,
		filters = [],
		filter = $bindable("all"),
		multiFilter = false,
		selectedFilters = $bindable<string[]>([]),
		sorts = [],
		sort = $bindable(""),
		selecting = $bindable(false),
		canSelect = false,
		children,
	}: Props = $props();
	const effectivePlaceholder = $derived(placeholder ?? $_("common.search"));

	let searchOpen = $state(false);
	let sheetOpen = $state(false);
	let menu = $state<{ at: { x: number; y: number; align: "end" }; items: MenuItem[]; label: string } | null>(null);
	function open(e: MouseEvent, label: string, opts: ListOption[], cur: string, set: (v: string) => void) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { at: { x: r.right, y: r.bottom + 4, align: "end" }, label, items: opts.map((o) => ({ label: o.label, icon: o.value === cur ? Check : undefined, onselect: () => set(o.value) })) };
	}
	function toggleMultiFilter(v: string) {
		if (v === "all") {
			selectedFilters = [];
			return;
		}
		selectedFilters = selectedFilters.includes(v) ? selectedFilters.filter((x) => x !== v) : [...selectedFilters, v];
	}
	function openMultiFilterMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = {
			at: { x: r.right, y: r.bottom + 4, align: "end" },
			label: $_("common.filter"),
			items: filters.map((o) => ({
				label: o.label,
				checked: o.value === "all" ? selectedFilters.length === 0 : selectedFilters.includes(o.value),
				onselect: () => toggleMultiFilter(o.value),
			})),
		};
	}
	const hasFilters = $derived(filters.length > 1);
	const hasSorts = $derived(sorts.length > 1);
	const activeFilterLabel = $derived(!multiFilter && filter !== "all" ? filters.find((f) => f.value === filter)?.label : undefined);
	const filterActive = $derived(multiFilter ? selectedFilters.length > 0 : filter !== "all");
	const sortActive = $derived(hasSorts && !!sort && sort !== sorts[0].value);
	const anyFilterOrSortActive = $derived(filterActive || sortActive);

	function resetFilterSort() {
		if (hasFilters) {
			if (multiFilter) selectedFilters = [];
			else filter = "all";
		}
		if (hasSorts) sort = sorts[0].value;
	}
	function isFilterSelected(v: string) {
		if (multiFilter) return v === "all" ? selectedFilters.length === 0 : selectedFilters.includes(v);
		return filter === v;
	}
	function pickFilter(v: string) {
		if (multiFilter) toggleMultiFilter(v);
		else filter = v;
	}
	function portal(node: HTMLElement) {
		const host = node.parentElement?.closest("dialog[open]") ?? document.body;
		host.appendChild(node);
		return { destroy: () => node.remove() };
	}
</script>

<svelte:window onkeydown={(e) => sheetOpen && e.key === "Escape" && (sheetOpen = false)} />

<div class="toolbar">
	{#if searchOpen || query}
		<div class="search">
			<Input bind:value={query} placeholder={effectivePlaceholder} aria-label={effectivePlaceholder} autofocus>{#snippet leading()}<Search />{/snippet}</Input>
		</div>
	{/if}
	{#if multiFilter && selectedFilters.length}
		{#each selectedFilters as fv (fv)}
			{@const lbl = filters.find((f) => f.value === fv)?.label ?? fv}
			<button type="button" class="filter-chip" title={$_("common.clearFilter")} onclick={() => toggleMultiFilter(fv)}>
				<span>{lbl}</span>
				<span class="x" aria-hidden="true">×</span>
			</button>
		{/each}
	{:else if activeFilterLabel}
		<button type="button" class="filter-chip" title={$_("common.clearFilter")} onclick={() => (filter = "all")}>
			<span>{activeFilterLabel}</span>
			<span class="x" aria-hidden="true">×</span>
		</button>
	{/if}
	<IconButton size="sm" label={$_("common.search")} active={searchOpen || !!query} onclick={() => ((searchOpen = !searchOpen), !searchOpen && (query = ""))}><Search /></IconButton>
	{#if layout.mobile}
		{#if hasFilters || hasSorts}
			<IconButton size="sm" label={$_("common.filterAndSort")} active={anyFilterOrSortActive} onclick={() => (sheetOpen = true)}><SlidersHorizontal /></IconButton>
		{/if}
	{:else}
		{#if hasFilters}
			{#if multiFilter}
				<IconButton size="sm" label={$_("common.filter")} active={selectedFilters.length > 0} onclick={openMultiFilterMenu}><Filter /></IconButton>
			{:else}
				<IconButton size="sm" label="{$_('common.filter')} ({filters.find((f) => f.value === filter)?.label ?? ''})" active={filter !== "all"} onclick={(e) => open(e, $_("common.filter"), filters, filter, (v) => (filter = v))}><Filter /></IconButton>
			{/if}
		{/if}
		{#if hasSorts}
			<IconButton size="sm" label="{$_('common.sort')} ({sorts.find((s) => s.value === sort)?.label ?? ''})" active={sortActive} onclick={(e) => open(e, $_("common.sort"), sorts, sort, (v) => (sort = v))}><ArrowUpDown /></IconButton>
		{/if}
	{/if}
	{#if canSelect}
		<IconButton size="sm" label={selecting ? $_("common.stopSelect") : $_("common.multiSelect")} active={selecting} onclick={() => (selecting = !selecting)}><ListChecks /></IconButton>
	{/if}
	{#if children}{@render children()}{/if}
</div>
{#if menu}<ContextMenu at={menu.at} label={menu.label} items={menu.items} onclose={() => (menu = null)} />{/if}

<div style="display:contents">
	{#if sheetOpen}
		<div use:portal class="fs-portal">
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
			<div class="fs-scrim" onclick={() => (sheetOpen = false)}></div>
			<div class="fs-sheet" role="dialog" aria-modal="true" aria-label={$_("common.filterAndSort")}>
				<div class="fs-handle" aria-hidden="true"></div>
				<div class="fs-head">
					<h3>{$_("common.filterAndSort")}</h3>
					<div class="fs-head-acts">
						{#if anyFilterOrSortActive}
							<button type="button" class="fs-reset" onclick={resetFilterSort}><RotateCcw />{$_("common.reset")}</button>
						{/if}
						<IconButton size="sm" label={$_("common.close")} onclick={() => (sheetOpen = false)}><X /></IconButton>
					</div>
				</div>
				<div class="fs-body">
					{#if hasSorts}
						<section class="fs-sec">
							<div class="fs-sec-title"><ArrowUpDown /><span>{$_("common.sort")}</span></div>
							<div class="fs-chips" role="radiogroup" aria-label={$_("common.sort")}>
								{#each sorts as o (o.value)}
									<button type="button" role="radio" aria-checked={sort === o.value} class="fs-chip" class:on={sort === o.value} onclick={() => (sort = o.value)}>
										{#if sort === o.value}<Check />{/if}
										<span>{o.label}</span>
									</button>
								{/each}
							</div>
						</section>
					{/if}
					{#if hasFilters}
						<section class="fs-sec">
							<div class="fs-sec-title">
								<Filter />
								<span>{$_("common.filter")}</span>
								{#if multiFilter && selectedFilters.length}
									<span class="fs-badge">{selectedFilters.length}</span>
								{/if}
							</div>
							<div class="fs-chips" role={multiFilter ? "group" : "radiogroup"} aria-label={$_("common.filter")}>
								{#each filters as o (o.value)}
									{@const on = isFilterSelected(o.value)}
									<button type="button" role={multiFilter ? "checkbox" : "radio"} aria-checked={on} class="fs-chip" class:on onclick={() => pickFilter(o.value)}>
										{#if on}<Check />{/if}
										<span>{o.label}</span>
									</button>
								{/each}
							</div>
						</section>
					{/if}
				</div>
			</div>
		</div>
	{/if}
</div>

<style>
	.toolbar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	.search {
		width: min(260px, 50vw);
	}
	.filter-chip {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: var(--control-sm);
		padding: 0 10px;
		border: 1px solid color-mix(in oklab, var(--accent) 45%, var(--border));
		border-radius: var(--radius-full);
		background: var(--accent-soft);
		color: var(--accent-text);
		font: inherit;
		font-size: var(--text-xs);
		font-weight: 600;
		cursor: pointer;
		transition: background var(--duration-fast) var(--ease);
	}
	.filter-chip:hover {
		background: var(--accent-soft-hover);
	}
	.filter-chip .x {
		font-size: 13px;
		line-height: 1;
		opacity: 0.75;
	}
	@media (max-width: 900px) {
		.toolbar {
			width: 100%;
		}
		.search {
			flex: 1 1 100%;
			width: 100%;
			order: 10;
		}
	}
	.fs-portal {
		position: fixed;
		inset: 0;
		z-index: var(--z-menu);
		pointer-events: none;
	}
	.fs-scrim {
		position: fixed;
		inset: 0;
		z-index: calc(var(--z-menu) - 1);
		background: rgb(0 0 0 / 0.4);
		pointer-events: auto;
	}
	.fs-sheet {
		position: fixed;
		left: 0;
		right: 0;
		bottom: 0;
		z-index: var(--z-menu);
		display: flex;
		flex-direction: column;
		max-height: 75dvh;
		padding: var(--space-2) var(--space-4) calc(var(--space-5) + env(safe-area-inset-bottom));
		border-top: 1px solid var(--border);
		border-radius: var(--radius-lg) var(--radius-lg) 0 0;
		background: var(--surface);
		box-shadow: var(--shadow-lg);
		pointer-events: auto;
		animation: fsSheetIn 180ms var(--ease);
	}
	@keyframes fsSheetIn {
		from {
			transform: translateY(100%);
		}
	}
	.fs-handle {
		width: 36px;
		height: 4px;
		margin: 2px auto var(--space-2);
		border-radius: 999px;
		background: var(--border-strong);
		flex: none;
	}
	.fs-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding-bottom: var(--space-3);
		border-bottom: 1px solid var(--border);
		flex: none;
	}
	.fs-head h3 {
		margin: 0;
		font-size: var(--text-md);
		font-weight: 700;
		color: var(--text);
	}
	.fs-head-acts {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.fs-reset {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: 28px;
		padding: 0 8px;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		font-weight: 600;
		cursor: pointer;
	}
	.fs-reset :global(svg) {
		width: 13px;
		height: 13px;
	}
	.fs-reset:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.fs-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-4) var(--space-1) var(--space-1);
		overflow-y: auto;
	}
	.fs-sec {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.fs-sec-title {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-xs);
		font-weight: 700;
		color: var(--text-muted);
	}
	.fs-sec-title :global(svg) {
		width: 14px;
		height: 14px;
	}
	.fs-badge {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-width: 18px;
		height: 18px;
		padding: 0 5px;
		border-radius: 999px;
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: 11px;
		font-weight: 700;
	}
	.fs-chips {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.fs-chip {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		min-height: 36px;
		padding: 6px 12px;
		border: 1px solid var(--border);
		border-radius: var(--radius-full);
		background: var(--bg);
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
		transition:
			background var(--duration-fast) var(--ease),
			border-color var(--duration-fast) var(--ease),
			color var(--duration-fast) var(--ease);
	}
	.fs-chip :global(svg) {
		width: 14px;
		height: 14px;
		flex: none;
	}
	.fs-chip.on {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--accent-text);
		font-weight: 600;
	}
</style>
