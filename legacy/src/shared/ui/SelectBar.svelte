<script lang="ts">
	// 여러 개 고르기 줄: 모두 선택 · (추가 동작) · N개 삭제
	import type { Snippet } from "svelte";
	import { _ } from "svelte-i18n";
	import { Trash2, X } from "@lucide/svelte";
	import Button from "./Button.svelte";
	import IconButton from "./IconButton.svelte";

	interface Props {
		count: number;
		/** "개" / "장" */
		unit?: string;
		onall: () => void;
		onclear?: () => void;
		ondelete: () => void;
		onclose?: () => void;
		/** 삭제 옆 다른 동작 (예: 태그 달기) */
		children?: Snippet;
	}
	let { count, unit, onall, onclear, ondelete, onclose, children }: Props = $props();
	const effectiveUnit = $derived(unit ?? $_("common.unitItem"));
</script>

<div class="selbar" role="toolbar" aria-label={$_("sharedControls.selectToolbarAria")}>
	<div class="sel-head">
		<span class="picked-count">{$_("common.selectedCount", { values: { count, unit: effectiveUnit } })}</span>
		<div class="sel-toggles">
			<Button size="sm" variant="ghost" onclick={onall}>{$_("common.selectAll")}</Button>
			{#if onclear && count > 0}
				<Button size="sm" variant="ghost" onclick={onclear}>{$_("settings.dataSec.deselectAll")}</Button>
			{/if}
		</div>
		{#if onclose}
			<span class="sel-close-mobile"><IconButton size="sm" label={$_("common.stopSelect")} onclick={onclose}><X /></IconButton></span>
		{/if}
	</div>
	<div class="sel-acts">
		{#if children}{@render children()}{/if}
		<Button size="sm" variant="danger" disabled={!count} onclick={ondelete}>{#snippet icon()}<Trash2 />{/snippet}{$_("common.deleteCount", { values: { count, unit: effectiveUnit } })}</Button>
		{#if onclose}
			<span class="sel-close-desktop"><IconButton size="sm" label={$_("common.stopSelect")} onclick={onclose}><X /></IconButton></span>
		{/if}
	</div>
</div>

<style>
	/* 폭은 그 화면의 목록 폭을 따른다 (--selectbar-max, 없으면 꽉 채움) */
	.selbar {
		width: 100%;
		max-width: var(--selectbar-max, none);
		margin: 0 auto var(--space-3);
		box-sizing: border-box;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border: 1px solid color-mix(in oklab, var(--accent) 32%, var(--border));
		border-radius: var(--radius-md);
		background: var(--accent-soft);
		font-size: var(--text-sm);
	}
	.sel-head,
	.sel-toggles,
	.sel-acts {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.sel-toggles {
		gap: var(--space-1);
	}
	.picked-count {
		font-size: var(--text-xs);
		font-weight: 700;
		color: var(--accent-text);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.sel-close-mobile {
		display: none;
	}
	.sel-close-desktop {
		display: inline-flex;
	}
	/* 모바일: 스크롤해도 상단에 고정하고, 선택 상태 줄과 동작 버튼 줄을 2단으로 나눠 깨짐 방지 */
	@media (max-width: 720px) {
		.selbar {
			position: sticky;
			top: 0;
			z-index: var(--z-sticky);
			flex-direction: column;
			align-items: stretch;
			gap: var(--space-2);
			padding: var(--space-2) var(--space-3);
			background: color-mix(in oklab, var(--accent) 12%, var(--surface));
			box-shadow: var(--shadow-md);
			backdrop-filter: blur(10px);
			-webkit-backdrop-filter: blur(10px);
		}
		.sel-head {
			justify-content: space-between;
			gap: var(--space-1);
		}
		.picked-count {
			margin-right: auto;
			font-size: var(--text-sm);
		}
		.sel-close-mobile {
			display: inline-flex;
		}
		.sel-close-desktop {
			display: none;
		}
		.sel-acts {
			padding-top: var(--space-2);
			border-top: 1px solid color-mix(in oklab, var(--accent) 22%, var(--border));
		}
		.sel-acts > :global(button) {
			flex: 1;
			justify-content: center;
		}
	}
</style>
