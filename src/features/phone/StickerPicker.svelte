<script lang="ts">
	// 이모티콘 고르기 (5-K-3): 팩 탭, 그림을 누르면 바로 보냄. "추가"로 그림 파일을 골라 팩에 넣음
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Plus } from "@lucide/svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { promptText } from "$shared/stores/confirm.svelte";
	import { stickers } from "./stickers.svelte";

	let { onpick }: { onpick: (key: string) => void } = $props();
	let pack = $state<string | null>(null);
	onMount(() => void stickers.load());
	const current = $derived(pack ?? stickers.packs[0] ?? null);
	const items = $derived(stickers.list.filter((s) => s.pack === current));

	async function add() {
		const name = await promptText({ title: $_("phoneUi.stickerAddTitle"), message: $_("phoneUi.stickerPackName"), input: { value: current ?? "" } });
		if (!name?.trim()) return;
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths?.length) return;
		await stickers.add(name.trim(), paths);
		pack = name.trim();
	}
</script>

<div class="picker sc-phone-stickers">
	<div class="tabs" role="tablist" aria-label={$_("phoneUi.stickerPacks")}>
		{#each stickers.packs as p (p)}
			<button type="button" role="tab" aria-selected={current === p} class:on={current === p} onclick={() => (pack = p)}>{p}</button>
		{/each}
		<button type="button" class="add" aria-label={$_("phoneUi.stickerAddTitle")} title={$_("phoneUi.stickerAddTitle")} onclick={add}><Plus /></button>
	</div>
	{#if items.length}
		<div class="grid">
			{#each items as s (s.key)}
				<button type="button" class="st" title={s.key} aria-label={s.key} onclick={() => onpick(s.key)}><img src={fileSrc(s.path)} alt="" loading="lazy" /></button>
			{/each}
		</div>
	{:else}
		<p class="empty">{$_("phoneUi.stickerEmpty")}</p>
	{/if}
</div>

<style>
	.picker {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3) var(--space-3);
		max-height: 260px;
	}
	.tabs {
		display: flex;
		gap: 4px;
		overflow-x: auto;
		flex: none;
	}
	.tabs button {
		flex: none;
		padding: 2px 10px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.tabs button.on {
		background: var(--accent-soft);
		color: var(--text);
	}
	.tabs .add {
		display: grid;
		place-items: center;
		padding: 2px 6px;
	}
	.tabs .add :global(svg) {
		width: 14px;
		height: 14px;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(64px, 1fr));
		gap: var(--space-2);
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
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
