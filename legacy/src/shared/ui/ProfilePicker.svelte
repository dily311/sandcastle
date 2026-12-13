<script lang="ts">
	// 프로필 고르기: 지금 고른 프로필(아바타 + 이름)을 누르면 목록이 뜬다.
	// 대화(페르소나), 게임(플레이어), 폰(주인) 패널이 같은 모양을 쓴다.
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { Search, UserCog, X } from "@lucide/svelte";
	import Avatar from "./Avatar.svelte";
	import type { AvatarFit } from "$ipc/bindings";
	import { fileSrc } from "$shared/ipc/file";

	export interface ProfileOption {
		id: string;
		name: string;
		display: string | null;
		avatar?: string | null;
		/** 프로필 그림 확대·위치 (5-E-17-3) */
		avatarFit?: AvatarFit | null;
		color?: string | null;
		description?: string | null;
		/** 목록을 나눌 제목 (예: "페르소나", "캐릭터") */
		group?: string;
	}

	let {
		options,
		value,
		label,
		hint,
		onchange,
		onmanage,
		manageLabel,
	}: {
		options: ProfileOption[];
		value: string | null | undefined;
		label?: string;
		/** 고른 프로필 이름 아래에 설명 대신 보여줄 글 */
		hint?: string;
		onchange: (id: string) => void;
		/** 하단 추가·관리 동작 (주면 팝오버 맨 아래에 버튼 표시) */
		onmanage?: () => void;
		manageLabel?: string;
	} = $props();

	const effectiveLabel = $derived(label ?? $_("settings.sharedUi.changeProfile"));
	const effectiveManageLabel = $derived(manageLabel ?? $_("settings.sharedUi.addManage"));

	const current = $derived(options.find((o) => o.id === value) ?? null);
	let open = $state(false);
	let query = $state("");
	let button: HTMLButtonElement | undefined = $state();
	let popoverEl: HTMLDivElement | undefined = $state();
	let searchEl: HTMLInputElement | undefined = $state();
	let popPos = $state<{ left: number; top?: number; bottom?: number; width: number; maxHeight: number }>({
		left: 0,
		top: 0,
		width: 240,
		maxHeight: 340,
	});

	function positionPopover() {
		if (!button) return;
		// 패널 스크롤에 잘리지 않게 버튼 기준 고정 위치. 최대 높이를 제한하고 아래 공간이 부족하면 위로 연다
		const r = button.getBoundingClientRect();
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

	function pick(id: string) {
		close();
		if (id !== value) onchange(id);
	}

	function onKey(e: KeyboardEvent) {
		if (!open) return;
		if (e.key === "Escape") {
			e.stopPropagation();
			close();
			button?.focus();
		}
	}

	function onWindowDown(e: PointerEvent) {
		if (!open) return;
		const t = e.target as Node | null;
		if (!t) return;
		if (button?.contains(t) || popoverEl?.contains(t)) return;
		close();
	}

	const groups = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const list = q
			? options.filter(
					(o) =>
						o.name.toLowerCase().includes(q) ||
						(o.display ?? "").toLowerCase().includes(q) ||
						(o.group ?? "").toLowerCase().includes(q),
				)
			: options;
		const out: { title?: string; items: ProfileOption[] }[] = [];
		for (const o of list) {
			const last = out[out.length - 1];
			if (last && last.title === o.group) last.items.push(o);
			else out.push({ title: o.group, items: [o] });
		}
		return out;
	});
</script>

<svelte:window
	onpointerdown={onWindowDown}
	onkeydown={onKey}
	onresize={() => {
		if (open) positionPopover();
	}}
/>

<button bind:this={button} type="button" class="pcur" aria-haspopup="listbox" aria-expanded={open} aria-label={effectiveLabel} onclick={() => void toggle()}>
	<Avatar name={current?.name ?? "?"} src={fileSrc(current?.avatar)} fit={current?.avatarFit} color={current?.color || null} size={40} />
	<span class="pt">
		<b>{current?.name ?? $_("common.none")}</b>
		{#if hint}<small>{hint}</small>{:else if current?.display}<small>{current.display}</small>{/if}
	</span>
</button>

{#if open}
	<div
		bind:this={popoverEl}
		class="ppop"
		role="listbox"
		aria-label={effectiveLabel}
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
		<div class="plist">
			{#if groups.length === 0 && query.trim()}
				<div class="empty">{$_("settings.sharedUi.noMatchingProfile", { values: { query: query.trim() } })}</div>
			{:else}
				{#each groups as g, gi (gi)}
					{#if g.title}<p class="grp">{g.title}</p>{/if}
					{#each g.items as o (o.id)}
						<button type="button" class="opt" role="option" aria-selected={o.id === value} class:on={o.id === value} onclick={() => pick(o.id)}>
							<Avatar name={o.name} src={fileSrc(o.avatar)} fit={o.avatarFit} color={o.color || null} size={28} />
							<span class="pt"><b>{o.name}</b>{#if o.display}<small>{o.display}</small>{/if}</span>
						</button>
					{/each}
				{/each}
			{/if}
		</div>
		{#if onmanage}
			<div class="pfoot">
				<button
					type="button"
					class="opt manage"
					onclick={() => {
						close();
						onmanage();
					}}
				>
					<UserCog />
					<span>{effectiveManageLabel}</span>
				</button>
			</div>
		{/if}
	</div>
{/if}

<style>
	.pcur,
	.ppop .opt {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		width: 100%;
		padding: var(--space-2);
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.pcur {
		border: 1px solid var(--border);
		background: var(--surface);
	}
	.pcur:hover,
	.ppop .opt:hover {
		background: var(--surface-hover);
	}
	.pt {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		line-height: 1.3;
	}
	.pt b {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.pt small {
		color: var(--text-muted);
		font-size: var(--text-xs);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.ppop {
		position: fixed;
		z-index: var(--z-popover);
		overflow: hidden;
		display: flex;
		flex-direction: column;
		padding: 6px;
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-lg);
		background: var(--surface);
		backdrop-filter: blur(14px);
		-webkit-backdrop-filter: blur(14px);
		box-shadow: var(--shadow-lg);
		animation: up var(--duration-fast) var(--ease);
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
	.plist {
		display: flex;
		flex-direction: column;
		gap: 1px;
		overflow-y: auto;
		min-height: 0;
		flex: 1;
	}
	.empty {
		padding: var(--space-3);
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.45;
	}
	@keyframes up {
		from {
			opacity: 0;
			transform: translateY(4px);
		}
	}
	.ppop .opt.on {
		background: var(--accent-soft);
	}
	.ppop .opt:focus-visible {
		outline-offset: -2px;
	}
	.pfoot {
		flex-shrink: 0;
		margin-top: 4px;
		padding-top: 4px;
		border-top: 1px solid var(--border);
	}
	.ppop .opt.manage {
		gap: var(--space-2);
		padding: 7px var(--space-2);
		color: var(--text-muted);
		font-size: var(--text-xs);
		font-weight: 500;
	}
	.ppop .opt.manage:hover {
		color: var(--text);
	}
	.ppop .opt.manage :global(svg) {
		width: 14px;
		height: 14px;
		flex: none;
	}
	.grp {
		margin: 6px 8px 2px;
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
</style>
