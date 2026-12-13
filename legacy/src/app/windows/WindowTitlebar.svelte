<script lang="ts">
	// 메신저·대화방 창의 제목 줄 (5-I-5): 프레임 없는 창 설정(테마)은 모든 창의 운영체제 제목 줄을 끄므로,
	// 그때는 이 줄이 창을 끌고(drag region) 최소화·최대화·닫기를 맡는다. 프레임이 있으면 그리지 않는다.
	import { _ } from "svelte-i18n";
	import { Minus, Square, X } from "@lucide/svelte";
	import { getCurrentWindow } from "@tauri-apps/api/window";
	import { theme } from "$app/theme.svelte";

	let { title }: { title: string } = $props();
	const win = __IS_TAURI__ ? getCurrentWindow() : null;
</script>

{#if theme.setting.isFrameless}
	<header class="wbar sc-window-titlebar" data-tauri-drag-region>
		<span class="t" data-tauri-drag-region>{title}</span>
		<div class="btns">
			<button aria-label={$_("settings.chrome.minimize")} title={$_("settings.chrome.minimize")} onclick={() => win?.minimize()}><Minus /></button>
			<button aria-label={$_("settings.chrome.maximize")} title={$_("settings.chrome.maximize")} onclick={() => win?.toggleMaximize()}><Square /></button>
			<button class="close" aria-label={$_("common.close")} title={$_("common.close")} onclick={() => win?.close()}><X /></button>
		</div>
	</header>
{/if}

<style>
	.wbar {
		display: flex;
		align-items: center;
		height: var(--titlebar-height);
		padding-left: var(--space-3);
		background: var(--bg);
		border-bottom: 1px solid var(--border);
		flex: none;
		user-select: none;
	}
	.t {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.btns {
		display: flex;
		align-self: stretch;
	}
	.btns button {
		display: grid;
		place-items: center;
		width: 40px;
		border: none;
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.btns button:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.btns .close:hover {
		background: var(--danger);
		color: white;
	}
	.btns :global(svg) {
		width: 14px;
		height: 14px;
	}
</style>
