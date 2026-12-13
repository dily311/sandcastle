<script lang="ts">
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { Check, ChevronDown, ChevronRight, Ellipsis, Search, TriangleAlert, X } from "@lucide/svelte";
	import { promptText } from "$shared/stores/confirm.svelte";
	import { ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { findProvider, modelLabel, reasoningOf } from "./providers";

	export interface ModelPickerProfile {
		id?: string;
		provider: string;
		model?: string;
		customModels?: string[];
	}

	interface Props {
		profile: ModelPickerProfile | undefined;
		value: string | null | undefined;
		onchange: (model: string | null) => void;
		oncustomadd?: (model: string) => void;
		label?: string;
		effort?: string;
		oneffort?: (effort: string) => void;
	}
	let { profile, value, onchange, oncustomadd, label, effort = "auto", oneffort }: Props = $props();
	const effectiveLabel = $derived(label ?? $_("settings.more2.modelDefault"));

	let localCustom = $state<string[]>([]);
	$effect(() => {
		void profile?.id;
		void profile?.provider;
		localCustom = [];
		closeAll();
	});

	const entry = $derived(findProvider(profile?.provider));
	const shortNameOf = (id: string) => modelLabel(entry, id);

	const groups = $derived.by(() => {
		if (!profile) return [];
		const seen = new Set<string>();
		const out: { label: string; items: { id: string; name: string }[] }[] = [];
		const map = new Map<string, { id: string; name: string }[]>();
		const add = (id: string | null | undefined, group: string) => {
			if (!id || seen.has(id)) return;
			seen.add(id);
			let list = map.get(group);
			if (!list) {
				list = [];
				map.set(group, list);
				out.push({ label: group, items: list });
			}
			list.push({ id, name: shortNameOf(id) });
		};
		if (profile.model) add(profile.model, $_("settings.more2.modelGroupDefault"));
		for (const g of entry?.modelList ?? []) for (const m of g.model) add(m.modelId, g.label);
		for (const m of profile.customModels ?? []) add(m, $_("settings.more2.modelGroupCustom"));
		for (const m of localCustom) add(m, $_("settings.more2.modelGroupCustom"));
		add(value, $_("settings.more2.modelGroupCustom"));
		return out;
	});

	const effectiveModel = $derived(value || profile?.model || null);
	const reasoning = $derived(oneffort ? reasoningOf(effectiveModel) : null);

	const EFFORT_LABELS = $derived<Record<string, string>>({
		auto: $_("settings.more2.effortAuto"),
		none: $_("settings.more2.effortOff"),
		off: $_("settings.more2.effortOff"),
		minimal: $_("settings.more2.effortMinimal"),
		low: $_("settings.more2.effortLow"),
		medium: $_("settings.more2.effortMedium"),
		high: $_("settings.more2.effortHigh"),
		xhigh: $_("settings.more2.effortXhigh"),
		max: $_("settings.more2.effortMax"),
	});
	const effortLabel = (lvl: string) => EFFORT_LABELS[lvl.toLowerCase()] ?? lvl;

	let open = $state(false);
	let subOpen = $state(false);
	let query = $state("");
	let triggerEl = $state<HTMLButtonElement | undefined>();
	let popoverEl = $state<HTMLDivElement | undefined>();
	let searchEl = $state<HTMLInputElement | undefined>();
	let subEl = $state<HTMLDivElement | undefined>();
	let popPos = $state({ left: 0, top: 0, width: 240, maxHeight: 340 });
	let subPos = $state({ left: 0, top: 0 });
	let subCloseTimer: ReturnType<typeof setTimeout> | null = null;

	const filteredGroups = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return groups;
		return groups
			.map((g) => ({
				label: g.label,
				items: g.items.filter((m) => m.name.toLowerCase().includes(q) || m.id.toLowerCase().includes(q)),
			}))
			.filter((g) => g.items.length > 0);
	});

	const hasExactQueryMatch = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return true;
		return groups.some((g) => g.items.some((m) => m.id.toLowerCase() === q));
	});

	function cancelSubTimer() {
		if (subCloseTimer) {
			clearTimeout(subCloseTimer);
			subCloseTimer = null;
		}
	}
	function scheduleSubClose() {
		cancelSubTimer();
		subCloseTimer = setTimeout(() => {
			subOpen = false;
		}, 140);
	}
	function closeAll() {
		cancelSubTimer();
		open = false;
		subOpen = false;
		query = "";
	}

	async function positionMain() {
		if (!triggerEl) return;
		const r = triggerEl.getBoundingClientRect();
		const width = Math.min(320, Math.max(r.width, 240));
		const pad = 8;
		const left = Math.max(pad, Math.min(r.left, window.innerWidth - width - pad));
		const spaceBelow = window.innerHeight - r.bottom - pad;
		const spaceAbove = r.top - pad;
		const openUp = spaceBelow < 220 && spaceAbove > spaceBelow;
		const maxHeight = Math.max(180, Math.min(380, (openUp ? spaceAbove : spaceBelow) - 8));
		popPos = {
			left,
			top: openUp ? Math.max(pad, r.top - maxHeight - 6) : r.bottom + 6,
			width,
			maxHeight,
		};
		await tick();
		if (openUp && popoverEl) {
			const actualH = popoverEl.getBoundingClientRect().height;
			popPos = { ...popPos, top: Math.max(pad, r.top - actualH - 6) };
		}
	}

	async function openSub() {
		cancelSubTimer();
		if (!reasoning || !oneffort) return;
		subOpen = true;
		await tick();
		if (!popoverEl) return;
		const mr = popoverEl.getBoundingClientRect();
		const subW = subEl?.getBoundingClientRect().width || 272;
		const subH = subEl?.getBoundingClientRect().height || 260;
		const gap = 8;
		const pad = 8;
		const fitsRight = mr.right + gap + subW <= window.innerWidth - pad;
		const left = fitsRight ? mr.right + gap : Math.max(pad, mr.left - gap - subW);
		const top = Math.max(pad, Math.min(mr.bottom - subH, window.innerHeight - subH - pad));
		subPos = { left, top };
	}

	async function toggleOpen() {
		if (!profile) return;
		if (open) {
			closeAll();
			return;
		}
		open = true;
		subOpen = false;
		query = "";
		await positionMain();
		if (!window.matchMedia?.("(pointer: coarse)").matches) {
			searchEl?.focus();
		}
	}

	function selectModel(next: string | null) {
		onchange(next);
		if (oneffort && effort !== "auto") {
			const r = reasoningOf(next || profile?.model || null);
			if (!r || !r.levels.includes(effort)) oneffort("auto");
		}
		closeAll();
	}

	function addCustomAndSelect(name: string) {
		const trimmed = name.trim();
		if (!trimmed) return;
		if (!localCustom.includes(trimmed)) {
			localCustom = [...localCustom, trimmed];
		}
		oncustomadd?.(trimmed);
		selectModel(trimmed);
	}

	function selectEffort(lvl: string) {
		oneffort?.(lvl);
		closeAll();
	}

	function onKey(e: KeyboardEvent) {
		if (!open) return;
		if (e.key === "Escape") {
			e.stopPropagation();
			closeAll();
			triggerEl?.focus();
		}
	}
	function onWindowDown(e: PointerEvent) {
		if (!open) return;
		const t = e.target as Node | null;
		if (!t) return;
		if (triggerEl?.contains(t) || popoverEl?.contains(t) || subEl?.contains(t)) return;
		closeAll();
	}

	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const items = $derived<MenuItem[]>([
		{ label: $_("settings.more2.typeModelMenu"), onselect: typeModel },
	]);
	function openMenu(e: MouseEvent) {
		closeAll();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}

	async function typeModel() {
		if (!profile) return;
		const t = await promptText({
			title: $_("settings.more2.typeModelTitle"),
			message: $_("settings.more2.typeModelMsg"),
			input: { value: effectiveModel ?? "", placeholder: $_("settings.more2.typeModelPlaceholder") },
			confirmLabel: $_("settings.more2.pickBtn"),
		});
		const name = t?.trim();
		if (!name) return;
		addCustomAndSelect(name);
	}
</script>

<svelte:window
	onkeydown={onKey}
	onpointerdown={onWindowDown}
	onresize={() => {
		if (open) void positionMain();
	}}
/>

<div class="picker">
	<button
		bind:this={triggerEl}
		type="button"
		class="trigger"
		class:open
		class:placeholder={!effectiveModel}
		aria-label={effectiveLabel}
		aria-haspopup="listbox"
		aria-expanded={open}
		disabled={!profile}
		onclick={toggleOpen}
	>
		<span class="trigger-text">{effectiveModel ? shortNameOf(effectiveModel) : $_("settings.more2.selectModelPlaceholder")}</span>
		{#if reasoning && oneffort && effort !== "auto"}
			<span class="trigger-pill">{effortLabel(effort)}</span>
		{/if}
		<ChevronDown class="chev" aria-hidden="true" />
	</button>
	<IconButton
		label={$_("settings.more2.modelMoreAria", { values: { label: effectiveLabel } })}
		size="sm"
		disabled={!profile}
		onclick={openMenu}
	>
		<Ellipsis />
	</IconButton>
</div>

{#if open}
	<div
		bind:this={popoverEl}
		class="popover"
		role="listbox"
		aria-label={effectiveLabel}
		style:left="{popPos.left}px"
		style:top="{popPos.top}px"
		style:width="{popPos.width}px"
		style:max-height="{popPos.maxHeight}px"
	>
		<div class="search-box">
			<Search class="search-ic" aria-hidden="true" />
			<input
				bind:this={searchEl}
				type="text"
				bind:value={query}
				placeholder={$_("settings.more2.searchModelPlaceholder")}
				aria-label={$_("settings.more2.searchModelAria", { values: { label: effectiveLabel } })}
				onkeydown={(e) => {
					if (e.key === "Enter" && query.trim() && filteredGroups.length === 0) {
						e.preventDefault();
						addCustomAndSelect(query);
					}
				}}
			/>
			{#if query}
				<button
					type="button"
					class="search-clear"
					aria-label={$_("settings.more2.clearSearchAria")}
					onclick={() => {
						query = "";
						searchEl?.focus();
					}}
				>
					<X />
				</button>
			{/if}
		</div>
		<div class="model-list">
			{#if groups.length === 0 && !query.trim()}
				<div class="empty">{$_("settings.more2.noModelsHint")}</div>
			{:else if filteredGroups.length === 0 && !query.trim()}
				<div class="empty">{$_("settings.more2.noMatchingModel", { values: { query: query.trim() } })}</div>
			{:else}
				{#each filteredGroups as g (g.label)}
					{#if filteredGroups.length > 1}
						<div class="group-label">{g.label}</div>
					{/if}
					{#each g.items as m (m.id)}
						{@const active = effectiveModel === m.id}
						<button
							type="button"
							role="option"
							aria-selected={active}
							class="opt"
							class:active
							title={m.name === m.id ? m.id : `${m.name} (${m.id})`}
							onclick={() => selectModel(m.id)}
							onmouseenter={() => {
								if (subOpen) scheduleSubClose();
							}}
						>
							<span class="opt-name">{m.name}</span>
							{#if active}<Check class="chk" />{/if}
						</button>
					{/each}
				{/each}
				{#if query.trim() && !hasExactQueryMatch}
					<button
						type="button"
						role="option"
						aria-selected={false}
						class="opt"
						onclick={() => addCustomAndSelect(query)}
					>
						<span class="opt-name">{$_("settings.more2.useTypedModel", { values: { model: query.trim() } })}</span>
					</button>
				{/if}
			{/if}
		</div>

		{#if reasoning && oneffort}
			<div class="divider"></div>
			<button
				type="button"
				class="effort-trigger"
				class:active={subOpen}
				aria-haspopup="menu"
				aria-expanded={subOpen}
				onmouseenter={() => void openSub()}
				onmouseleave={scheduleSubClose}
				onclick={() => (subOpen ? (subOpen = false) : void openSub())}
			>
				<span class="effort-title">{$_("settings.more2.reasoningEffort")}</span>
				<span class="effort-val">
					<span>{effortLabel(effort)}</span>
					<ChevronRight class="sub-chev" />
				</span>
			</button>
		{/if}
	</div>
{/if}

{#if open && subOpen && reasoning && oneffort}
	<div
		bind:this={subEl}
		class="submenu"
		role="menu"
		tabindex="-1"
		aria-label={$_("settings.more2.reasoningAria", { values: { label: effectiveLabel } })}
		style:left="{subPos.left}px"
		style:top="{subPos.top}px"
		onmouseenter={cancelSubTimer}
		onmouseleave={scheduleSubClose}
	>
		<p class="sub-desc">{$_("settings.more2.reasoningDesc")}</p>
		<div class="sub-list">
			<button
				type="button"
				role="menuitemradio"
				aria-checked={effort === "auto"}
				class="opt"
				class:active={effort === "auto"}
				onclick={() => selectEffort("auto")}
			>
				<span class="opt-left">
					<span class="opt-name">{$_("settings.more2.effortAuto")}</span>
					{#if reasoning.default}
						<span class="pill">{$_("settings.more2.reasoningDefaultPill", { values: { level: effortLabel(reasoning.default) } })}</span>
					{/if}
				</span>
				{#if effort === "auto"}<Check class="chk" />{/if}
			</button>
			{#each reasoning.levels as lvl (lvl)}
				{@const active = effort === lvl}
				{@const isRec = reasoning.default === lvl}
				{@const isHeavy = lvl === "max" || lvl === "xhigh"}
				<button type="button" role="menuitemradio" aria-checked={active} class="opt" class:active onclick={() => selectEffort(lvl)}>
					<span class="opt-left">
						<span class="opt-name">{effortLabel(lvl)}</span>
						{#if isRec}
							<span class="pill">{$_("settings.more2.recommended")}</span>
						{/if}
						{#if isHeavy}
							<span class="pill warn"><TriangleAlert class="warn-ic" />{$_("settings.more2.highUsage")}</span>
						{/if}
					</span>
					{#if active}<Check class="chk" />{/if}
				</button>
			{/each}
		</div>
	</div>
{/if}

<ContextMenu at={menu} {items} label={$_("settings.more2.modelMenuAria")} onclose={() => (menu = null)} />

<style>
	.picker {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
		width: 100%;
	}
	.trigger {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		height: var(--control-md);
		padding: 0 var(--space-3);
		background: var(--surface);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-sm);
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
		outline: none;
	}
	.trigger:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}
	.trigger:focus-visible,
	.trigger.open {
		border-color: var(--accent);
		box-shadow: 0 0 0 3px var(--focus-glow);
	}
	.trigger.placeholder .trigger-text {
		color: var(--text-muted);
	}
	.trigger-text {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.trigger-pill {
		flex-shrink: 0;
		padding: 1px 6px;
		border-radius: var(--radius-full, 999px);
		background: var(--bg-sunken);
		color: var(--text-muted);
		font-size: 11px;
		font-weight: 500;
	}
	.trigger :global(.chev) {
		width: 16px;
		height: 16px;
		flex-shrink: 0;
		color: var(--text-faint);
		transition: transform 0.12s ease;
	}
	.trigger.open :global(.chev) {
		transform: rotate(180deg);
	}

	.popover,
	.submenu {
		position: fixed;
		z-index: 1200;
		display: flex;
		flex-direction: column;
		padding: 6px;
		background: var(--surface);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-lg);
		box-shadow: 0 10px 30px rgba(0, 0, 0, 0.16), 0 2px 8px rgba(0, 0, 0, 0.08);
	}
	.search-box {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 5px 8px;
		margin-bottom: 4px;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		border: 1px solid var(--border);
		flex-shrink: 0;
	}
	.search-box:focus-within {
		border-color: var(--accent);
	}
	.search-box :global(.search-ic) {
		width: 14px;
		height: 14px;
		flex-shrink: 0;
		color: var(--text-faint);
	}
	.search-box input {
		flex: 1;
		min-width: 0;
		border: none;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-xs);
		outline: none;
	}
	.search-box input::placeholder {
		color: var(--text-faint);
	}
	.search-clear {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 16px;
		height: 16px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full, 999px);
		background: transparent;
		color: var(--text-faint);
		cursor: pointer;
	}
	.search-clear:hover {
		color: var(--text);
	}
	.search-clear :global(svg) {
		width: 12px;
		height: 12px;
	}
	.model-list {
		display: flex;
		flex-direction: column;
		gap: 1px;
		overflow-y: auto;
		min-height: 0;
	}
	.group-label {
		padding: 6px 10px 2px;
		font-size: 11px;
		font-weight: 600;
		color: var(--text-faint);
	}
	.empty {
		padding: var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.45;
	}
	.opt {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		width: 100%;
		padding: 7px 10px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
	}
	.opt:hover {
		background: var(--bg-sunken);
	}
	.opt:focus-visible {
		outline-offset: -2px;
	}
	.opt.active {
		font-weight: 500;
	}
	.opt-left {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.opt-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.opt :global(.chk) {
		width: 16px;
		height: 16px;
		flex-shrink: 0;
		color: var(--accent);
	}

	.divider {
		height: 1px;
		margin: 6px 4px;
		background: var(--border);
		flex-shrink: 0;
	}
	.effort-trigger {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		width: 100%;
		padding: 7px 10px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
		flex-shrink: 0;
	}
	.effort-trigger:hover,
	.effort-trigger.active {
		background: var(--bg-sunken);
	}
	.effort-title {
		font-weight: 500;
	}
	.effort-val {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.effort-val :global(.sub-chev) {
		width: 15px;
		height: 15px;
		color: var(--text-faint);
	}

	.submenu {
		width: 272px;
		padding: 8px;
		gap: 4px;
	}
	.sub-desc {
		margin: 0;
		padding: 4px 8px 6px;
		font-size: var(--text-xs);
		line-height: 1.45;
		color: var(--text-muted);
	}
	.sub-list {
		display: flex;
		flex-direction: column;
		gap: 1px;
	}
	.pill {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		padding: 1px 7px;
		border-radius: var(--radius-full, 999px);
		background: var(--bg-sunken);
		color: var(--text-muted);
		font-size: 11px;
		font-weight: 500;
		white-space: nowrap;
	}
	.pill.warn {
		background: var(--warning-soft);
		color: var(--warning);
	}
	.pill :global(.warn-ic) {
		width: 11px;
		height: 11px;
	}
</style>
