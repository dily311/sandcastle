<script lang="ts">
	// 폰 대화방 하단 '+' 액션 트레이 (감사 A-01: PhoneRoom.svelte에서 책임 분리)
	import { _ } from "svelte-i18n";
	import { Banknote, Eye, EyeOff, ImagePlus, MessageCirclePlus, PenLine, Smile, Square, Undo2, UserRoundPen, Zap } from "@lucide/svelte";
	import { ghost } from "$features/ghost/ghost.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { phone } from "./phone.svelte";

	let {
		convId,
		busy,
		impersonating,
		silent,
		qrOpen,
		draft,
		onpickimages,
		ontoggleimpersonate,
		onnudge,
		onopensticker,
		onopentransfer,
		ontogglesilent,
		ontoggleqr,
		onghostpress,
		onghostundo,
		onpeek,
		onclose,
	}: {
		convId: string;
		busy: boolean;
		impersonating: boolean;
		silent: boolean;
		qrOpen: boolean;
		draft: string;
		onpickimages: () => void;
		ontoggleimpersonate: () => void;
		onnudge: () => void;
		onopensticker: () => void;
		onopentransfer: () => void;
		ontogglesilent: () => void;
		ontoggleqr: () => void;
		onghostpress: () => void;
		onghostundo: () => void;
		onpeek: () => void;
		onclose: () => void;
	} = $props();
</script>

<div class="plus-tray" role="menu" aria-label={$_("finalPolish.phoneTrayAria")}>
	<button type="button" class="tray-btn" onclick={onpickimages}>
		<span class="tray-ic img"><ImagePlus /></span>
		<span>{$_("finalPolish.phoneSendImage")}</span>
	</button>
	<button type="button" class="tray-btn" class:active={impersonating} onclick={() => (ontoggleimpersonate(), onclose())}>
		<span class="tray-ic imp"><UserRoundPen /></span>
		<span>{impersonating ? $_("finalPolish.phoneImpersonateOn") : $_("finalPolish.phoneImpersonate")}</span>
	</button>
	<button type="button" class="tray-btn" disabled={busy} onclick={() => (onclose(), onnudge())}>
		<span class="tray-ic nudge"><MessageCirclePlus /></span>
		<span>{$_("finalPolish.phoneNudge")}</span>
	</button>
	<button type="button" class="tray-btn" disabled={busy} onclick={onopensticker}>
		<span class="tray-ic sticker-ic"><Smile /></span>
		<span>{$_("phoneUi.trayStickers")}</span>
	</button>
	<button type="button" class="tray-btn" disabled={busy} onclick={() => (onclose(), onopentransfer())}>
		<span class="tray-ic transfer-ic"><Banknote /></span>
		<span>{$_("phoneUi.trayTransfer")}</span>
	</button>
	<button type="button" class="tray-btn" class:active={silent} onclick={() => (ontogglesilent(), onclose())}>
		<span class="tray-ic silent-ic"><EyeOff /></span>
		<span>{silent ? $_("phoneUi.silentOff") : $_("phoneUi.traySilent")}</span>
	</button>
	{#if plugins.on("slash")}
		<button type="button" class="tray-btn" class:active={qrOpen} onclick={() => (ontoggleqr(), onclose())}>
			<span class="tray-ic qr-ic"><Zap /></span>
			<span>{$_("phoneUi.trayQuickReply")}</span>
		</button>
	{/if}
	{#if plugins.on("ghostwrite")}
		{#if ghost.isRunning(convId)}
			<button type="button" class="tray-btn" onclick={() => (onclose(), ghost.cancel(convId))}>
				<span class="tray-ic ghost-ic"><Square /></span>
				<span>{$_("extraTools.ghostStopAria")}</span>
			</button>
		{:else}
			<button type="button" class="tray-btn" disabled={busy} onclick={() => (onclose(), onghostpress())}>
				<span class="tray-ic ghost-ic"><PenLine /></span>
				<span>{$_("phoneUi.trayGhostwrite")}</span>
			</button>
			{#if ghost.canUndo(convId, draft)}
				<button type="button" class="tray-btn" onclick={() => (onclose(), onghostundo())}>
					<span class="tray-ic ghost-ic"><Undo2 /></span>
					<span>{$_("extraTools.ghostUndoAria")}</span>
				</button>
			{/if}
		{/if}
	{/if}
	{#if phone.isCharacterPhone}
		<button type="button" class="tray-btn" disabled={busy} onclick={() => (onclose(), onpeek())}>
			<span class="tray-ic peek-ic"><Eye /></span>
			<span>{$_("finalPolish.phonePeek")}</span>
		</button>
	{/if}
</div>

<style>
	.plus-tray {
		display: grid;
		grid-template-columns: repeat(4, 1fr);
		gap: 12px 8px;
		padding: 14px 16px 26px;
		background: var(--surface-2);
		border-top: 1px solid var(--border);
	}
	.tray-btn {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		border: none;
		background: none;
		color: var(--text-muted);
		font: inherit;
		font-size: 11.5px;
		cursor: pointer;
	}
	.tray-btn:disabled {
		opacity: 0.45;
		cursor: default;
	}
	.tray-btn.active .tray-ic {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.tray-ic {
		display: grid;
		place-items: center;
		width: 46px;
		height: 46px;
		border-radius: 16px;
		color: #fff;
	}
	.tray-ic :global(svg) {
		width: 22px;
		height: 22px;
	}
	.tray-ic.img {
		background: #34c759;
	}
	.tray-ic.imp {
		background: #ff9500;
	}
	.tray-ic.nudge {
		background: var(--accent);
	}
	.tray-ic.peek-ic {
		background: #5856d6;
	}
	.tray-ic.sticker-ic {
		background: #ff6b81;
	}
	.tray-ic.transfer-ic {
		background: #ffcd4a;
		color: #2b2100;
	}
	.tray-ic.silent-ic {
		background: #8e8e93;
	}
	.tray-ic.qr-ic {
		background: #ffcc00;
	}
	.tray-ic.ghost-ic {
		background: #af52de;
	}
</style>
