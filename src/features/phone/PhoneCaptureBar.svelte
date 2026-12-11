<script lang="ts">
	// 폰 대화방 캡처 모드 하단 바 (감사 A-01: PhoneRoom.svelte에서 책임 분리)
	import { _ } from "svelte-i18n";
	import { Copy, Download, Images } from "@lucide/svelte";
	import { Button, IconButton } from "$shared/ui";

	let {
		pickedCount,
		shooting,
		anon = $bindable(false),
		oncancel,
		ontogallery,
		ondownload,
		oncopy,
	}: {
		pickedCount: number;
		shooting: boolean;
		anon: boolean;
		oncancel: () => void;
		ontogallery: () => void;
		ondownload: () => void;
		oncopy: () => void;
	} = $props();
</script>

<div class="capture-bar sc-phone-capture-bar">
	<small aria-live="polite">{pickedCount === 0 ? $_("phoneUi.captureStart") : pickedCount === 1 ? $_("phoneUi.captureEnd") : $_("phoneUi.captureRestart")}</small>
	<span>{$_("phoneUi.capturePicked", { values: { n: pickedCount } })}</span>
	<label class="anon"><input type="checkbox" disabled={shooting} bind:checked={anon} />{$_("phoneUi.captureAnon")}</label>
	<Button size="sm" variant="ghost" disabled={shooting} onclick={oncancel}>{$_("common.cancel")}</Button>
	<IconButton size="sm" label={$_("phoneUi.captureToGallery")} disabled={!pickedCount || shooting} onclick={ontogallery}><Images /></IconButton>
	<IconButton size="sm" label={$_("phoneUi.captureDownload")} disabled={!pickedCount || shooting} onclick={ondownload}><Download /></IconButton>
	<IconButton size="sm" label={$_("phoneUi.captureCopy")} disabled={!pickedCount || shooting} onclick={oncopy}><Copy /></IconButton>
</div>

<style>
	.capture-bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-top: 1px solid var(--border);
		font-size: var(--text-sm);
	}
	.capture-bar small {
		flex-basis: 100%;
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.capture-bar > span {
		flex: 1;
	}
	.capture-bar .anon {
		display: flex;
		align-items: center;
		gap: 4px;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
