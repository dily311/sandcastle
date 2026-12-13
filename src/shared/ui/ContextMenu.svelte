<script lang="ts" module>
	import type { Component } from "svelte";
	export interface MenuItem {
		label: string;
		icon?: Component;
		danger?: boolean;
		disabled?: boolean;
		separator?: boolean;
		visible?: boolean;
		checked?: boolean;
		id?: string;
		value?: string;
		children?: MenuItem[];
		swatch?: string;
		onselect?: () => void;
	}
</script>

<script lang="ts">
	import { onDestroy } from "svelte";
	import { _ } from "svelte-i18n";

	interface Props {
		at: { x: number; y: number; align?: "start" | "end"; above?: boolean } | null;
		items: MenuItem[];
		footer?: MenuItem[];
		sheet?: boolean;
		mobile?: boolean;
		label?: string;
		onclose: () => void;
	}
	let { at, items, footer = [], sheet = false, mobile = false, label, onclose }: Props = $props();
	const resolvedLabel = $derived(label ?? $_("ui.menu"));

	let el: HTMLDivElement | undefined = $state();
	let pos = $state({ x: 0, y: 0 });
	let overflows = $state(false);
	let maxH = $state<number | null>(null);
	let openSub = $state<string | null>(null);
	let inline = $state(false);
	const asSheet = $derived(sheet && mobile);
	$effect(() => {
		if (!at) openSub = null;
		else inline = window.innerWidth <= 900;
	});
	const keyOf = (it: MenuItem) => it.id ?? it.label;

	function portal(node: HTMLElement) {
		const host = node.parentElement?.closest("dialog[open]") ?? document.body;
		host.appendChild(node);
		return { destroy: () => node.remove() };
	}

	function placeSub(node: HTMLElement, side: boolean) {
		if (!side) return;
		const margin = 8;
		node.classList.remove("flip");
		node.style.top = "";
		node.style.left = "";
		node.style.right = "";
		let r = node.getBoundingClientRect();
		if (r.right > window.innerWidth - margin) {
			node.classList.add("flip");
			r = node.getBoundingClientRect();
			if (r.left < margin) {
				node.style.right = "auto";
				node.style.left = `${margin - r.left}px`;
				r = node.getBoundingClientRect();
			}
		}
		const overBottom = r.bottom - (window.innerHeight - margin);
		if (overBottom > 0) {
			const maxUp = Math.max(0, r.top - margin);
			node.style.top = `${-5 - Math.min(overBottom, maxUp)}px`;
		} else if (r.top < margin) {
			node.style.top = `${-5 + (margin - r.top)}px`;
		}
	}

	function placeMenu() {
		if (!at || !el) return;
		const margin = 8;
		const vv = window.visualViewport;
		const top = (vv?.offsetTop ?? 0) + margin;
		const bottom = (vv ? vv.offsetTop + vv.height : window.innerHeight) - margin;
		const width = vv?.width ?? window.innerWidth;
		const r = el.getBoundingClientRect();
		const full = el.scrollHeight + (el.offsetHeight - el.clientHeight);
		const maxX = Math.max(margin, width - r.width - margin);
		const left = at.align === "end" ? at.x - r.width : at.x;
		let y: number;
		let room: number;
		if (at.above) {
			const edge = Math.min(at.y, bottom);
			room = edge - top;
			y = Math.max(top, edge - Math.min(full, room));
		} else {
			room = bottom - top;
			y = Math.max(top, Math.min(at.y, bottom - Math.min(full, room)));
		}
		pos = { x: Math.max(margin, Math.min(left, maxX)), y };
		maxH = Math.max(120, room);
		overflows = full > room;
	}

	$effect(() => {
		const vv = window.visualViewport;
		if (!at || !vv) return;
		const re = () => placeMenu();
		vv.addEventListener("resize", re);
		vv.addEventListener("scroll", re);
		return () => {
			vv.removeEventListener("resize", re);
			vv.removeEventListener("scroll", re);
		};
	});

	let opener: HTMLElement | null = null;

	$effect(() => {
		if (!at || !el) return;
		void items;
		void openSub;
		if (!opener && document.activeElement instanceof HTMLElement && !el.contains(document.activeElement)) opener = document.activeElement;
		placeMenu();
		el.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
	});

	function restoreFocus() {
		const back = opener;
		opener = null;
		if (!back) return;
		setTimeout(() => {
			if (back.isConnected && (document.activeElement === document.body || !document.activeElement)) back.focus();
		});
	}
	$effect(() => {
		if (!at) restoreFocus();
	});
	onDestroy(restoreFocus);

	function onkeydown(e: KeyboardEvent) {
		if (e.key === "Escape") return onclose();
		if (e.key === "Tab") {
			e.preventDefault();
			return onclose();
		}
		if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
		e.preventDefault();
		const buttons = [...(el?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
		const i = buttons.indexOf(document.activeElement as HTMLButtonElement);
		buttons[(i + (e.key === "ArrowDown" ? 1 : buttons.length - 1)) % buttons.length]?.focus();
	}
</script>

<svelte:window onmousedown={(e) => at && el && !el.contains(e.target as Node) && onclose()} onblur={() => at && onclose()} onresize={() => at && placeMenu()} />

<div style="display:contents">
{#if at}
	<div use:portal class="ctx-portal">
		{#if asSheet}
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
			<div class="sheet-scrim" onclick={onclose}></div>
		{/if}
		<div
			bind:this={el}
			class="menu"
			class:sheet={asSheet}
			class:scroll={inline || overflows}
			role="menu"
			aria-label={resolvedLabel}
			tabindex="-1"
			style:left={asSheet ? undefined : `${pos.x}px`}
			style:top={asSheet ? undefined : `${pos.y}px`}
			style:max-height={asSheet || maxH === null ? undefined : `${maxH}px`}
			{onkeydown}
		>
			{#if asSheet}<div class="sheet-handle" aria-hidden="true"></div>{/if}
		{#each items as it}
			{#if it.visible === undefined || it.visible}
				{#if it.separator}<div class="sep" role="separator"></div>{/if}
				{#if it.children}
					<div class="has-sub" role="none" onmouseenter={() => !inline && !it.disabled && (openSub = keyOf(it))}>
						<button role="menuitem" aria-haspopup="menu" aria-expanded={openSub === keyOf(it)} disabled={it.disabled} onclick={() => (openSub = openSub === keyOf(it) ? null : keyOf(it))}>
							{#if it.icon}<it.icon />{/if}<span class="lbl">{it.label}</span>
							{#if it.value}<span class="val">{it.value}</span>{/if}<span class="arrow" class:open={inline && openSub === keyOf(it)} aria-hidden="true">›</span>
						</button>
						{#if openSub === keyOf(it)}
							<div class={inline ? "inline-sub" : "menu sub"} role="menu" aria-label={it.label} use:placeSub={!inline}>
								{#each it.children as ch (keyOf(ch))}
									{#if ch.visible === undefined || ch.visible}
										{#if ch.separator}<div class="sep" role="separator"></div>{/if}
										<button
											role={ch.checked === undefined ? "menuitem" : "menuitemradio"}
											aria-checked={ch.checked}
											class:danger={ch.danger}
											disabled={ch.disabled}
											onclick={() => {
												ch.onselect?.();
												onclose();
											}}
										>
											{#if ch.icon}<ch.icon />{/if}<span class="lbl">{ch.label}</span>
											{#if ch.value}<span class="val">{ch.value}</span>{/if}
											{#if ch.checked}<span class="check" aria-hidden="true">✓</span>{/if}
										</button>
									{/if}
								{/each}
							</div>
						{/if}
					</div>
				{:else}
					<button
						role={it.checked === undefined ? "menuitem" : "menuitemradio"}
						aria-checked={it.checked}
						class:danger={it.danger}
						disabled={it.disabled}
						onmouseenter={() => (openSub = null)}
						onclick={() => {
							it.onselect?.();
							onclose();
						}}
					>
						{#if it.icon}<it.icon />{/if}<span class="lbl">{it.label}</span>
						{#if it.checked}<span class="check" aria-hidden="true">✓</span>{/if}
					</button>
				{/if}
			{/if}
		{/each}
		{#if footer.filter((f) => f.visible !== false).length}
			<div class="sep" role="separator"></div>
			<div class="foot">
				{#each footer.filter((f) => f.visible !== false) as f (f.id ?? f.label)}
					<button
						type="button"
						class="foot-btn"
						class:on={f.checked}
						aria-label={f.label}
						title={f.label}
						aria-pressed={f.checked}
						disabled={f.disabled}
						onclick={() => {
							f.onselect?.();
							onclose();
						}}>{#if f.swatch}<span class="dot" style:background={f.swatch}></span>{:else if f.icon}<f.icon />{/if}</button>
				{/each}
			</div>
		{/if}
		</div>
	</div>
{/if}
</div>

<style>
	.foot {
		display: flex;
		gap: 2px;
	}
	.foot-btn {
		justify-content: center;
		width: 34px;
		color: var(--text-muted);
	}
	.foot-btn.on {
		color: var(--accent);
	}
	.foot-btn.swatch {
		width: 30px;
	}
	.dot {
		width: 16px;
		height: 16px;
		border-radius: 50%;
		box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--text) 18%, transparent);
	}
	.foot-btn.swatch.on .dot {
		outline: 2px solid var(--text);
		outline-offset: 2px;
	}
	.ctx-portal {
		position: fixed;
		inset: 0;
		z-index: var(--z-menu);
		pointer-events: none;
	}
	.menu {
		position: fixed;
		z-index: var(--z-menu);
		pointer-events: auto;
		min-width: min(168px, calc(100vw - 16px));
		max-width: min(340px, calc(100vw - 16px));
		max-height: calc(100dvh - 16px);
		padding: 4px;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		box-shadow: var(--shadow-lg);
		outline: none;
		animation: in var(--duration-fast) var(--ease);
	}
	@keyframes in {
		from {
			opacity: 0;
			transform: scale(0.97);
		}
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 30px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
	}
	button :global(svg) {
		width: 15px;
		height: 15px;
		color: var(--text-muted);
	}
	button:hover:not(:disabled),
	button:focus-visible {
		background: var(--surface-hover);
		outline: none;
	}
	button:disabled {
		opacity: 0.45;
		cursor: default;
	}
	.danger,
	.danger :global(svg) {
		color: var(--danger);
	}
	.check {
		margin-left: auto;
		padding-left: var(--space-3);
		color: var(--accent-text);
		font-weight: 700;
	}
	.menu.scroll {
		max-height: calc(100dvh - 16px);
		overflow-y: auto;
	}
	.lbl {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.has-sub {
		position: relative;
	}
	.inline-sub {
		padding: 0 0 2px var(--space-3);
	}
	.menu.sub {
		position: absolute;
		z-index: 1;
		top: -5px;
		left: calc(100% + 2px);
		max-width: min(280px, calc(100vw - 16px));
		max-height: calc(100dvh - 16px);
		overflow-y: auto;
		animation: none;
	}
	.menu.sub:global(.flip) {
		left: auto;
		right: calc(100% + 2px);
	}
	.val {
		flex: none;
		max-width: 45%;
		margin-left: auto;
		padding-left: var(--space-4);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.val + .check {
		margin-left: var(--space-2);
		padding-left: 0;
	}
	.arrow.open {
		transform: rotate(90deg);
	}
	.val + .arrow {
		margin-left: var(--space-1);
	}
	.arrow {
		flex: none;
		display: inline-block;
		transition: transform var(--duration-fast) var(--ease);
		margin-left: auto;
		color: var(--text-faint);
		font-size: var(--text-md);
		line-height: 1;
	}
	.menu.sheet {
		left: 0;
		right: 0;
		bottom: 0;
		top: auto;
		width: 100%;
		min-width: 100%;
		max-width: 100%;
		max-height: 75dvh;
		padding: var(--space-2) var(--space-3) calc(var(--space-4) + env(safe-area-inset-bottom));
		border-radius: var(--radius-lg) var(--radius-lg) 0 0;
		border-bottom: none;
		animation: sheetIn 180ms var(--ease);
	}
	.menu.sheet button {
		height: 42px;
		padding: 0 var(--space-3);
		font-size: var(--text-md);
		border-radius: var(--radius-sm);
	}
	.sheet-scrim {
		position: fixed;
		inset: 0;
		z-index: calc(var(--z-menu) - 1);
		background: rgb(0 0 0 / 0.4);
		pointer-events: auto;
	}
	.sheet-handle {
		width: 36px;
		height: 4px;
		margin: 2px auto var(--space-2);
		border-radius: 999px;
		background: var(--border-strong);
	}
	@keyframes sheetIn {
		from {
			transform: translateY(100%);
		}
	}
	.sep {
		height: 1px;
		margin: 4px 2px;
		background: var(--border);
	}
</style>
