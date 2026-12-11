<script lang="ts">
	// 검색 가능한 선택 팝오버 (ModelPicker · ProfilePicker와 같은 높이 제한·검색 UI)
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { Check, ChevronDown, Search, X } from "@lucide/svelte";

	export interface SearchSelectOption {
		value: string;
		label: string;
		disabled?: boolean;
		group?: string;
	}

	let {
		value,
		options,
		onchange,
		label,
		placeholder,
		disabled = false,
		class: className = "",
	}: {
		value: string;
		options: SearchSelectOption[];
		onchange: (value: string) => void;
		label?: string;
		placeholder?: string;
		disabled?: boolean;
		class?: string;
	} = $props();

	const effectiveLabel = $derived(label ?? placeholder ?? "");
	const current = $derived(options.find((o) => o.value === value) ?? null);

	let open = $state(false);
	let query = $state("");
	let triggerEl: HTMLButtonElement | undefined = $state();
	let popoverEl: HTMLDivElement | undefined = $state();
	let searchEl: HTMLInputElement | undefined = $state();
	let popPos = $state<{ left: number; top?: number; bottom?: number; width: number; maxHeight: number }>({
		left: 0,
		top: 0,
		width: 240,
		maxHeight: 340,
	});

	const groups = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = q
			? options.filter((o) => o.label.toLowerCase().includes(q) || (o.group ?? "").toLowerCase().includes(q))
			: options;
		const out: { title?: string; items: SearchSelectOption[] }[] = [];
		for (const o of list) {
			const last = out[out.length - 1];
			if (last && last.title === o.group) last.items.push(o);
			else out.push({ title: o.group, items: [o] });
		}
		return out;
	});

	function positionPopover() {
		if (!triggerEl) return;
		const r = triggerEl.getBoundingClientRect();
		const pad = 8;
		const width = Math.min(Math.max(r.width, 220), window.innerWidth - pad * 2);
		const left = Math.max(pad, Math.min(r.left, window.innerWidth - width - pad));
		const spaceBelow = window.innerHeight - r.bottom - pad;
		const spaceAbove = r.top - pad;
		const openUp = spaceBelow < 220 && spaceAbove > spaceBelow;
		const maxHeight = Math.max(180, Math.min(380, (openUp ? spaceAbove : spaceBelow) - 8));
		popPos = openUp
			? { left, bottom: window.innerHeight - r.top + 6, width, maxHeight }
			: { left, top: r.bottom + 6, width, maxHeight };
	}

	function close() {
		open = false;
		query = "";
	}

	async function toggle() {
		if (disabled) return;
		if (open) {
			close();
			return;
		}
		open = true;
		query = "";
		positionPopover();
		await tick();
		if (!window.matchMedia?.("(pointer: coarse)").matches) {
			searchEl?.focus();
		}
	}

	function pick(next: string) {
		close();
		if (next !== value) onchange(next);
	}

	function onKey(e: KeyboardEvent) {
		if (!open) return;
		if (e.key === "Escape") {
			e.stopPropagation();
			close();
			triggerEl?.focus();
		}
	}

	function onWindowDown(e: PointerEvent) {
		if (!open) return;
		const t = e.target as Node | null;
		if (!t) return;
		if (triggerEl?.contains(t) || popoverEl?.contains(t)) return;
		close();
	}
</script>

<svelte:window
	onpointerdown={onWindowDown}
	onkeydown={onKey}
	onresize={() => {
		if (open) positionPopover();
	}}
/>

<button
	bind:this={triggerEl}
	type="button"
	class="trigger {className}"
	class:open
	class:placeholder={!current && !!placeholder}
	aria-label={effectiveLabel || undefined}
	aria-haspopup="listbox"
	aria-expanded={open}
	{disabled}
	onclick={() => void toggle()}
>
	<span class="trigger-text">{current?.label ?? placeholder ?? ""}</span>
	<ChevronDown class="chev" aria-hidden="true" />
</button>

{#if open}
	<div
		bind:this={popoverEl}
		class="popover"
		role="listbox"
		aria-label={effectiveLabel || undefined}
		style:left="{popPos.left}px"
		style:top={popPos.top !== undefined ? `${popPos.top}px` : undefined}
		style:bottom={popPos.bottom !== undefined ? `${popPos.bottom}px` : undefined}
		style:width="{popPos.width}px"
		style:max-height="{popPos.maxHeight}px"
	>
		{#if options.length > 0}
			<div class="search-box">
				<Search class="search-ic" aria-hidden="true" />
				<input
					bind:this={searchEl}
					type="text"
					bind:value={query}
					placeholder={$_("settings.sharedUi.searchProfilePlaceholder")}
					aria-label={$_("settings.sharedUi.searchProfileAria", { values: { label: effectiveLabel } })}
				/>
				{#if query}
					<button
						type="button"
						class="search-clear"
						aria-label={$_("settings.sharedUi.clearSearchAria")}
						onclick={() => {
							query = "";
							searchEl?.focus();
						}}
					>
						<X />
					</button>
				{/if}
			</div>
		{/if}
		<div class="opt-list">
			{#if groups.length === 0 && query.trim()}
				<div class="empty">{$_("settings.sharedUi.noMatchingProfile", { values: { query: query.trim() } })}</div>
			{:else}
				{#each groups as g, gi (gi)}
					{#if g.title}<div class="group-label">{g.title}</div>{/if}
					{#each g.items as o (o.value)}
						{@const active = o.value === value}
						<button
							type="button"
							role="option"
							aria-selected={active}
							class="opt"
							class:active
							disabled={o.disabled}
							title={o.label}
							onclick={() => pick(o.value)}
						>
							<span class="opt-name">{o.label}</span>
							{#if active}<Check class="chk" />{/if}
						</button>
					{/each}
				{/each}
			{/if}
		</div>
	</div>
{/if}

<style>
	.trigger {
		position: relative;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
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

	.popover {
		position: fixed;
		z-index: var(--z-popover);
		display: flex;
		flex-direction: column;
		overflow: hidden;
		padding: 6px;
		background: var(--surface);
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-lg);
		backdrop-filter: blur(14px);
		-webkit-backdrop-filter: blur(14px);
		box-shadow: var(--shadow-lg);
		animation: up var(--duration-fast) var(--ease);
	}
	@keyframes up {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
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
	.opt-list {
		display: flex;
		flex-direction: column;
		gap: 1px;
		overflow-y: auto;
		min-height: 0;
		flex: 1;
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
	.opt:focus-visible {
		outline-offset: -2px;
	}
	.opt:hover:not(:disabled) {
		background: var(--surface-hover);
	}
	.opt:disabled {
		opacity: 0.45;
		cursor: not-allowed;
	}
	.opt.active {
		background: var(--accent-soft);
		color: var(--accent-text);
		font-weight: 500;
	}
	.opt-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.opt :global(.chk) {
		width: 14px;
		height: 14px;
		flex-shrink: 0;
		color: var(--accent-text);
	}
</style>
