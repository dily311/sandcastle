<script lang="ts">
	// 메신저 설정 (메신저·폰 대화방 머리의 톱니): 이 폰 주인의 새 대화방 기본값(배경화면·이모티콘) + 폰 API(메시지·SNS, 모든 폰에 적용)
	import { _ } from "svelte-i18n";
	import { Dialog } from "$shared/ui";
	import PhoneDefaults from "./PhoneDefaults.svelte";
	import PhoneRoomDefaults from "./PhoneRoomDefaults.svelte";

	/** `owner`: 폰 주인 (없으면 API만) */
	let { owner, onclose }: { owner?: { key: string; name: string } | null; onclose: () => void } = $props();
	let open = $state(true);
</script>

<Dialog bind:open title={$_("phoneUi.messengerSettings")} size="sm" {onclose}>
	<div class="body">
		{#if owner}
			<PhoneRoomDefaults {owner} />
			<hr />
		{/if}
		<PhoneDefaults />
	</div>
</Dialog>

<style>
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	hr {
		width: 100%;
		margin: 0;
		border: none;
		border-top: 1px solid var(--border);
	}
</style>
