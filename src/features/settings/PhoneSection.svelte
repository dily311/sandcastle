<script lang="ts">
	// 설정 > 폰: 폰 화면 오른쪽 패널의 정보 탭과 같은 설정 (PhoneSettings)
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { phone } from "$features/phone/phone.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import PhoneSettings from "$features/phone/PhoneSettings.svelte";
	import StickerPacks from "$features/phone/StickerPacks.svelte";
	import { stickerManager } from "$features/phone/stickerManager.svelte";
	import { stickers } from "$features/phone/stickers.svelte";
	import { Button } from "$shared/ui";
	import { Smile } from "@lucide/svelte";

	// 폰 화면을 열지 않았어도 주인·연락처를 읽어 둔다 (주인 고르기에 필요)
	onMount(() => {
		void phone.init();
		void stickers.load();
	});
</script>

<Section title={$_("settings.phoneSec.title")} lead={$_("settings.phoneSec.lead")}>
	{#if stickerManager.open}
		<!-- 이모티콘 팩 관리 (5-L-2): 설정 > 폰 > 이모티콘 > 팩 관리 -->
		<Group>
			<div class="pad"><StickerPacks onback={() => (stickerManager.open = false)} /></div>
		</Group>
	{:else}
		<Group title={$_("phoneUi.trayStickers")}>
			<div class="stickers-row">
				<Smile aria-hidden="true" />
				<span>{$_("phoneUi.stickerSummary", { values: { packs: stickers.packs.length, count: stickers.list.length } })}</span>
				<Button size="sm" variant="secondary" onclick={() => (stickerManager.open = true)}>{$_("phoneUi.stickerManage")}</Button>
			</div>
		</Group>
		<Group title={$_("phoneExtra.phoneHeading")}>
			<div class="pad"><PhoneSettings /></div>
		</Group>
	{/if}
</Section>

<style>
	.stickers-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-4);
		font-size: var(--text-sm);
	}
	.stickers-row span {
		flex: 1;
		color: var(--text-muted);
	}
	.stickers-row :global(svg) {
		width: 18px;
		height: 18px;
		color: var(--text-muted);
	}
	.pad {
		padding: var(--space-4) 0;
	}
</style>
