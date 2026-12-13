<script lang="ts">
	// 주 동작 버튼 + 옆 화살표 메뉴 (예: "새로 만들기" ⌄ 가져오기). 캐릭터·게임·로어북·이미지 화면이 같이 씀
	import { ChevronDown, Plus } from "@lucide/svelte";
	import type { Component } from "svelte";
	import { _ } from "svelte-i18n";
	import ContextMenu, { type MenuItem } from "./ContextMenu.svelte";

	interface Props {
		label: string;
		onclick: () => void;
		/** 화살표 메뉴 항목 */
		items: MenuItem[];
		icon?: Component;
		disabled?: boolean;
		/** 화살표 버튼의 화면 낭독기 이름 */
		menuLabel?: string;
		size?: "sm" | "md";
	}
	let { label, onclick, items, icon: Icon = Plus, disabled = false, menuLabel, size = "md" }: Props = $props();
	const resolvedMenuLabel = $derived(menuLabel ?? $_("ui.moreActions"));

	let box: HTMLDivElement | undefined = $state();
	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	function open() {
		const r = box?.getBoundingClientRect();
		if (r) menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}
</script>

<div class="split" class:sm={size === "sm"} bind:this={box}>
	<button type="button" class="split-main" aria-label={label} title={label} {disabled} {onclick}><Icon /><span class="split-label">{label}</span></button>
	<button type="button" class="split-more" aria-label={resolvedMenuLabel} title={resolvedMenuLabel} aria-haspopup="menu" aria-expanded={!!menu} onclick={open}><ChevronDown /></button>
</div>
<ContextMenu at={menu} label={resolvedMenuLabel} {items} sheet onclose={() => (menu = null)} />

<style>
	.split {
		display: inline-flex;
		align-items: stretch;
		border-radius: var(--radius-sm);
		background: var(--accent);
		color: var(--text-on-accent);
		box-shadow: var(--shadow-sm);
		flex-shrink: 0;
	}
	button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: var(--control-md);
		border: none;
		background: transparent;
		color: inherit;
		font: inherit;
		font-size: var(--text-sm);
		font-weight: 600;
		/* 좁은 화면에서도 아이콘·글자를 한 줄로 (body의 overflow-wrap: anywhere 때문에 "새로/만들기"로 꺾이던 것). Button과 같게 */
		white-space: nowrap;
		cursor: pointer;
		transition: background var(--duration-fast) var(--ease);
	}
	.sm button {
		height: var(--control-sm);
	}
	button:hover:not(:disabled) {
		background: var(--accent-hover);
	}
	button:disabled {
		opacity: 0.55;
		cursor: default;
	}
	/* 이름이 .main이면 옛 전역 스타일(지금은 없앤 global.css의 .main: 세로 flex)에 걸려 아이콘·글자가 위아래로 놓였다 */
	.split-main {
		padding: 0 var(--space-3) 0 var(--space-3);
		border-radius: var(--radius-sm) 0 0 var(--radius-sm);
	}
	.split-more {
		padding: 0 8px;
		border-left: 1px solid color-mix(in oklab, var(--text-on-accent) 35%, transparent);
		border-radius: 0 var(--radius-sm) var(--radius-sm) 0;
	}
	.split :global(svg) {
		flex-shrink: 0;
		width: 16px;
		height: 16px;
	}
	.split-more :global(svg) {
		width: 18px;
		height: 18px;
	}
	/* 모바일: '새로 만들기' 글자를 숨기고 + 아이콘만 표시해 도구 줄 공간을 확보 */
	@media (max-width: 900px) {
		.split-label {
			display: none;
		}
		button {
			height: var(--control-sm);
		}
		.split-main {
			padding: 0 8px;
		}
		.split-more {
			padding: 0 6px;
		}
	}
</style>
