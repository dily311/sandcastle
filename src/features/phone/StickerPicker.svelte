<script lang="ts">
	// 이모티콘 고르기 (5-K-3·5-L): 팩 탭은 대표 그림, 그림을 누르면 바로 보냄. 팩 만들기·고치기는 설정 > 폰 > 이모티콘 (5-L-2)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Settings2 } from "@lucide/svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { nav } from "$app/nav.svelte";
	import { currentWindowKind } from "$app/windows/windowKind";
	import { stickers, type Sticker } from "./stickers.svelte";
	import { stickerManager } from "./stickerManager.svelte";

	/** `packs`: 이 대화방에서 쓸 팩만 (null이면 모든 팩) */
	let { onpick, packs = null }: { onpick: (s: Sticker) => void; packs?: string[] | null } = $props();
	let pack = $state<string | null>(null);
	onMount(() => void stickers.load());
	const shownPacks = $derived(packs ? stickers.packs.filter((p) => packs.includes(p.name)) : stickers.packs);
	const current = $derived(pack && shownPacks.some((p) => p.name === pack) ? pack : (shownPacks[0]?.name ?? null));
	const items = $derived(stickers.list.filter((s) => s.pack === current));
	// 메신저·대화방 창에는 설정 화면이 없어 관리 단추를 두지 않음
	const canManage = !currentWindowKind();

	function manage() {
		stickerManager.open = true;
		nav.go({ page: "settings", tab: "phone" });
	}
</script>

<div class="picker sc-phone-stickers">
	<div class="tabs" role="tablist" aria-label={$_("phoneUi.stickerPacks")}>
		{#each shownPacks as p (p.name)}
			<button type="button" role="tab" aria-selected={current === p.name} aria-label={p.name} title={p.name} class:on={current === p.name} onclick={() => (pack = p.name)}>
				{#if p.cover}<img src={fileSrc(p.cover)} alt="" />{:else}{p.name}{/if}
			</button>
		{/each}
		{#if canManage}
			<button type="button" class="manage" aria-label={$_("phoneUi.stickerManage")} title={$_("phoneUi.stickerManage")} onclick={manage}><Settings2 /></button>
		{/if}
	</div>
	{#if items.length}
		<div class="grid">
			{#each items as s (s.key)}
				<button type="button" class="st" title={s.description || s.name} aria-label={s.description || s.name} onclick={() => onpick(s)}><img src={fileSrc(s.path)} alt="" loading="lazy" /></button>
			{/each}
		</div>
	{:else}
		<p class="empty">{$_("phoneUi.stickerEmpty")}</p>
	{/if}
</div>

<style>
	.picker {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3) var(--space-3);
	}
	.tabs {
		display: flex;
		gap: 4px;
		padding: var(--space-1);
		overflow-x: auto;
		flex: none;
	}
	.tabs button {
		flex: none;
		display: grid;
		place-items: center;
		min-width: 36px;
		height: 36px;
		padding: 2px 8px;
		border: 1px solid transparent;
		border-radius: var(--radius-md);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.tabs button img {
		width: 28px;
		height: 28px;
		object-fit: contain;
	}
	.tabs button.on {
		background: var(--accent-soft);
		border-color: var(--accent);
		color: var(--text);
	}
	.tabs .manage {
		margin-left: auto;
	}
	.tabs .manage :global(svg) {
		width: 16px;
		height: 16px;
	}
	.grid {
		flex: 1;
		min-height: 0;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
		align-content: start;
		gap: var(--space-2);
		padding: var(--space-1);
		overflow-y: auto;
	}
	.st {
		aspect-ratio: 1;
		padding: 4px;
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		cursor: pointer;
	}
	.st:hover {
		background: var(--surface-hover);
	}
	.st img {
		width: 100%;
		height: 100%;
		object-fit: contain;
	}
	.empty {
		flex: 1;
		margin: 0;
		display: grid;
		place-items: center;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
