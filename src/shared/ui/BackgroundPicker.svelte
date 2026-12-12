<script lang="ts">
	// 배경 고르기: 없음 · 사용자 이미지(모달에서 저장된 이미지/에셋/생성 이미지 선택) · 이미지 올리기 · 기본 그라데이션
	// 값: null(없음) / "preset:<id>" / 이미지 경로
	import { _ } from "svelte-i18n";
	import { Ban, Camera, ChevronDown, Images } from "@lucide/svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { GRADIENTS, gradientCss } from "./backgrounds";
	import ImageLibraryDialog, { type PickerImageTab as LibraryTab } from "./ImageLibraryDialog.svelte";

	export type PickerImageTab = LibraryTab;

	interface Props {
		value: string | null;
		/** 올려 둔 배경 이미지 경로들 (제거 가능한 목록) */
		images: string[];
		/** 추가 이미지 탭 (예: 이미지 카드에서 캐릭터 에셋·대화 생성 이미지) */
		extraTabs?: PickerImageTab[];
		onpick: (value: string | null) => void;
		/** 이미지 올리기 (없으면 올리기 칸을 숨김) */
		onupload?: () => void;
		/** 올린 이미지 지우기 (없으면 지우기 버튼 숨김) */
		onremove?: (path: string) => void;
		/** "없음" 칸 보이기 */
		allowNone?: boolean;
		label?: string;
	}
	let { value, images, extraTabs = [], onpick, onupload, onremove, allowNone = true, label }: Props = $props();
	const effectiveLabel = $derived(label ?? $_("settings.sharedUi.bgLabel"));

	let expanded = $state(false);
	let row: HTMLDivElement | undefined = $state();
	let overflowing = $state(false);
	const isCustomPath = $derived(!!value && !value.startsWith("preset:") && !["sea", "dusk", "sand", "night", "forest"].includes(value));
	const count = $derived(1 + (onupload ? 1 : 0) + (allowNone ? 1 : 0) + (isCustomPath ? 1 : 0) + GRADIENTS.length);

	let modalOpen = $state(false);
	$effect(() => {
		void count;
		const el = row;
		if (!el || expanded) return;
		let frame = 0;
		const check = () => {
			cancelAnimationFrame(frame);
			frame = requestAnimationFrame(() => (overflowing = el.scrollWidth > el.clientWidth + 1));
		};
		check();
		const ro = new ResizeObserver(check);
		ro.observe(el);
		return () => {
			cancelAnimationFrame(frame);
			ro.disconnect();
		};
	});
</script>

<div class="picker" class:expanded role="radiogroup" aria-label={effectiveLabel}>
	<div class="tiles" bind:this={row}>
		{#if onupload}
			<button type="button" class="tile upload" title={$_("settings.sharedUi.uploadNewImg")} aria-label={$_("settings.sharedUi.uploadNewImg")} onclick={onupload}><Camera /></button>
		{/if}
		<button type="button" class="tile library" class:on={isCustomPath} title={$_("settings.sharedUi.pickFromUserImages")} aria-label={$_("settings.sharedUi.pickFromUserImages")} onclick={() => (modalOpen = true)}>
			{#if isCustomPath && value}
				<img src={fileSrc(value)} alt="" loading="lazy" />
				<span class="lib-badge" aria-hidden="true"><Images /></span>
			{:else}
				<Images />
			{/if}
		</button>
		{#if allowNone}
			<button type="button" class="tile none" class:on={!value} role="radio" aria-checked={!value} title={$_("common.none")} aria-label={$_("settings.sharedUi.noBgAria")} onclick={() => onpick(null)}><Ban /></button>
		{/if}
		{#each GRADIENTS as g (g.id)}
			{@const v = `preset:${g.id}`}
			{@const gname = $_(`uiPolish.gradients.${g.id}`, { default: g.name })}
			<button type="button" class="tile" class:on={value === v} role="radio" aria-checked={value === v} title={gname} aria-label={gname} style:background={gradientCss(g)} onclick={() => onpick(v)}></button>
		{/each}
	</div>
	{#if overflowing || expanded}
		<button type="button" class="more" aria-expanded={expanded} onclick={() => (expanded = !expanded)}>
			{expanded ? $_("settings.sharedUi.collapse") : $_("settings.sharedUi.expand")}<ChevronDown class={expanded ? "up" : ""} />
		</button>
	{/if}
</div>

<ImageLibraryDialog open={modalOpen} {value} {images} {extraTabs} {onupload} {onremove} {allowNone} noneLabel={$_("settings.sharedUi.noBgAria")} onpick={onpick} onclose={() => (modalOpen = false)} />

<style>
	.picker {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		max-width: 100%;
	}
	.picker.expanded {
		flex-direction: column;
		align-items: stretch;
	}
	.tiles {
		display: flex;
		gap: 8px;
		min-width: 0;
		flex: 1;
		overflow: hidden;
		padding: 8px 4px;
	}
	.expanded .tiles {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(48px, 1fr));
		grid-auto-rows: minmax(0, auto);
		gap: var(--space-2);
		overflow: visible;
		max-height: 260px;
		overflow-y: auto;
	}
	.tile {
		position: relative;
		flex: 0 0 auto;
		display: grid;
		place-items: center;
		width: 48px;
		height: 48px;
		padding: 0;
		border: none;
		border-radius: var(--radius-md);
		background: var(--surface-active);
		color: var(--text-muted);
		cursor: pointer;
		overflow: hidden;
		box-shadow: 0 0 0 1px var(--border);
	}
	.expanded .tile {
		width: 100%;
		height: auto;
		aspect-ratio: 1;
	}
	.tile:hover {
		filter: brightness(1.05);
	}
	.tile.on {
		box-shadow:
			0 0 0 2px var(--surface),
			0 0 0 4px var(--accent);
	}
	.tile img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.tile :global(svg) {
		width: 18px;
		height: 18px;
	}
	.library {
		background: var(--accent-soft);
		color: var(--accent-text);
	}
	.lib-badge {
		position: absolute;
		right: 3px;
		bottom: 3px;
		display: grid;
		place-items: center;
		width: 18px;
		height: 18px;
		border-radius: 5px;
		background: rgb(0 0 0 / 0.6);
		color: #fff;
	}
	.lib-badge :global(svg) {
		width: 11px;
		height: 11px;
	}
	.upload {
		background: var(--text-faint);
		color: var(--surface);
	}
	.more {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		flex-shrink: 0;
		align-self: center;
		padding: 4px 8px;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.expanded .more {
		align-self: flex-end;
	}
	.more:hover {
		background: var(--surface-hover);
	}
	.more :global(svg) {
		width: 14px;
		height: 14px;
		transition: transform var(--duration-fast) var(--ease);
	}
	.more :global(.up) {
		transform: rotate(180deg);
	}
</style>
