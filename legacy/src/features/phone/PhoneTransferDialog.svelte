<script lang="ts">
	// 폰 대화방 송금 입력 다이얼로그 (감사 A-01: PhoneRoom.svelte에서 책임 분리)
	import { _ } from "svelte-i18n";
	import { Button, Dialog, Input } from "$shared/ui";

	let {
		open = $bindable(false),
		onsend,
	}: {
		open: boolean;
		onsend: (amount: number, memo: string) => void;
	} = $props();

	let amount = $state(10000);
	let memo = $state("");

	function submit() {
		if (!(amount > 0)) return;
		const m = memo;
		memo = "";
		open = false;
		onsend(amount, m);
	}
</script>

<Dialog bind:open title={$_("phoneUi.trayTransfer")}>
	<div class="transfer-form">
		<label>{$_("phoneUi.transferAmount")}<Input type="number" min="1" step="1000" bind:value={amount} /></label>
		<label>{$_("phoneUi.transferMemo")}<Input bind:value={memo} maxlength={40} placeholder={$_("phoneUi.transferMemoPlaceholder")} /></label>
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (open = false)}>{$_("common.cancel")}</Button>
		<Button variant="primary" disabled={!(amount > 0)} onclick={submit}>{$_("phoneUi.transferSend")}</Button>
	{/snippet}
</Dialog>

<style>
	.transfer-form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.transfer-form label {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
</style>
