<script lang="ts">
	// 메신저·폰 대화방 머리의 톱니 (M47-3): 폰 API(메시지·SNS)를 고르는 창. 전역 설정이라 모든 폰에 적용된다
	import { _ } from "svelte-i18n";
	import { Dialog } from "$shared/ui";
	import PhoneDefaults from "./PhoneDefaults.svelte";

	let { onclose }: { onclose: () => void } = $props();
	let open = $state(true);
</script>

<Dialog bind:open title={$_("phoneExtra.apiHeading")} size="sm" {onclose}>
	<div class="body">
		<PhoneDefaults />
	</div>
</Dialog>

<style>
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
</style>
