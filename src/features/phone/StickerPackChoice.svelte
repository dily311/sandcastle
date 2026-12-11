<script lang="ts">
	// 대화방에서 쓸 이모티콘 팩 고르기: 모든 팩(null) 또는 고른 팩만 (내 이모티콘 고르기와 AI가 보내는 이모티콘 둘 다)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChipPicker, Switch } from "$shared/ui";
	import { stickers } from "./stickers.svelte";

	let { value, onchange }: { value: string[] | null; onchange: (packs: string[] | null) => void } = $props();
	onMount(() => void stickers.load());
	const options = $derived(stickers.packs.map((p) => ({ id: p.name, label: p.name })));
</script>

<div class="packs">
	<div class="row">
		<span>{$_("phoneUi.stickerAllPacks")}</span>
		<Switch checked={value === null} label={$_("phoneUi.stickerAllPacks")} hideLabel onchange={(v) => onchange(v ? null : stickers.packs.map((p) => p.name))} />
	</div>
	{#if value !== null}
		<ChipPicker {options} {value} label={$_("phoneUi.stickerPacks")} empty={$_("phoneUi.stickerNoPack")} onchange={(ids) => onchange(ids)} />
	{/if}
</div>

<style>
	.packs {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
</style>
