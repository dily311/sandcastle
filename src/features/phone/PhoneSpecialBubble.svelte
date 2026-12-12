<script lang="ts">
	// 폰 말풍선의 특별한 줄 (5-K, ADR-039): 송금 카드, 이모티콘, 채팅방 초대 알림
	import { _, locale } from "svelte-i18n";
	import { Banknote, UserPlus } from "@lucide/svelte";
	import type { Message } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import type { BubbleLine } from "./phone.svelte";
	import { transferOf, transferStatus } from "./extras";
	import { stickers } from "./stickers.svelte";
	import { fileSrc } from "$shared/ipc/file";
	import { onMount } from "svelte";

	onMount(() => {
		if (!stickers.loaded) void stickers.load();
	});

	let { line, msg, mine, onchange }: { line: BubbleLine; msg?: Message; mine: boolean; onchange?: () => void } = $props();

	const t = $derived(line.kind === "transfer" ? transferOf(line.text) : null);
	const status = $derived(transferStatus(msg));
	const money = (n: number) => new Intl.NumberFormat($locale ?? undefined, { style: "currency", currency: "KRW" }).format(n);
	let busy = $state(false);

	async function answer(s: "accepted" | "returned") {
		if (!msg) return;
		busy = true;
		try {
			await call(commands.setPhoneTransferStatus(msg.id, s), { source: "phone" });
			onchange?.();
		} finally {
			busy = false;
		}
	}
</script>

{#if line.kind === "invite"}
	<span class="invite sc-phone-invite"><UserPlus aria-hidden="true" />{$_("phoneUi.invitedLine", { values: { name: line.text } })}</span>
{:else if line.kind === "sticker"}
	{@const p = stickers.pathOf(line.text)}
	{#if p}<img class="sticker sc-phone-sticker" src={fileSrc(p)} alt={line.text} title={line.text} loading="lazy" />{:else}<span class="sticker-missing">{$_("phoneUi.stickerMissing", { values: { name: line.text } })}</span>{/if}
{:else if t}
	<div class="transfer sc-phone-transfer" data-status={status}>
		<div class="top"><Banknote aria-hidden="true" /><b>{money(t.amount)}</b></div>
		{#if t.memo}<p class="memo">{t.memo}</p>{/if}
		<div class="foot">
			{#if status === "accepted"}
				<span>{$_("phoneUi.transferAccepted")}</span>
			{:else if status === "returned"}
				<span>{$_("phoneUi.transferReturned")}</span>
			{:else if mine || !msg}
				<span>{$_("phoneUi.transferPending")}</span>
			{:else}
				<button type="button" disabled={busy} onclick={() => answer("accepted")}>{$_("phoneUi.transferAccept")}</button>
				<button type="button" disabled={busy} onclick={() => answer("returned")}>{$_("phoneUi.transferReturn")}</button>
			{/if}
		</div>
	</div>
{/if}

<style>
	.invite {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 3px 10px;
		border-radius: 999px;
		background: color-mix(in oklab, var(--text) 8%, transparent);
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.invite :global(svg) {
		width: 12px;
		height: 12px;
	}
	.sticker {
		width: 120px;
		height: 120px;
		object-fit: contain;
	}
	.sticker-missing {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.transfer {
		width: 200px;
		max-width: 100%;
		border-radius: var(--radius-lg);
		overflow: hidden;
		background: #ffcd4a;
		color: #2b2100;
	}
	.transfer[data-status="returned"] {
		opacity: 0.6;
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-3) var(--space-1);
		font-size: var(--text-lg);
	}
	.top :global(svg) {
		width: 20px;
		height: 20px;
	}
	.memo {
		margin: 0;
		padding: 0 var(--space-3) var(--space-2);
		font-size: var(--text-sm);
	}
	.foot {
		display: flex;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		background: rgba(255, 255, 255, 0.55);
		font-size: var(--text-xs);
	}
	.foot button {
		flex: 1;
		padding: 4px 0;
		border: none;
		border-radius: var(--radius-sm);
		background: #2b2100;
		color: #ffcd4a;
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.foot button + button {
		background: transparent;
		color: #2b2100;
		border: 1px solid #2b2100;
	}
</style>
