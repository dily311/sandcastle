<script lang="ts">
	import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { toasts } from "$shared/stores/toast.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";

	/**
	 * 자리는 설정 > 알림에서 고름. 기본은 머리줄 아래 가운데 — 아래에 두면 입력창·전송 단추·탐색 막대를, 오른쪽 위는 패널을 가릴 수 있음 (M96-1, M97-9).
	 * narrow: 휴대폰 머리줄(52px)·아래 탐색 막대가 더 높음
	 */
	let { narrow = false }: { narrow?: boolean } = $props();
	const pos = $derived(appSetting.value?.toastPosition ?? "top-center");
	const bottom = $derived(pos.startsWith("bottom"));

	const icons = { info: Info, success: CircleCheck, warning: TriangleAlert, error: CircleAlert };
</script>

<div class="stack pos-{pos}" class:bottom class:narrow aria-live="polite" aria-relevant="additions">
	{#each toasts.items as t (t.id)}
		{@const Icon = icons[t.tone]}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div
			class="toast {t.tone}"
			class:clickable={t.dismissOnClick}
			role={t.tone === "error" ? "alert" : "status"}
			tabindex={t.dismissOnClick ? 0 : undefined}
			onclick={() => {
				if (t.dismissOnClick) toasts.dismiss(t.id, true);
			}}
			onkeydown={(e) => {
				if (t.dismissOnClick && (e.key === "Enter" || e.key === " ")) {
					e.preventDefault();
					toasts.dismiss(t.id, true);
				}
			}}
		>
			<Icon class="ic" />
			<div class="txt">
				<p>{t.message}</p>
				{#if t.progress}
					{#if !t.progress.indeterminate && typeof t.progress.total === "number" && t.progress.total > 0}
						<progress class="prog" max={t.progress.total} value={t.progress.current ?? 0}></progress>
					{:else}
						<progress class="prog"></progress>
					{/if}
				{/if}
				{#if t.detail}<small>{t.detail}</small>{/if}
			</div>
			{#if t.action}
				<button
					class="act"
					onclick={(e) => {
						e.stopPropagation();
						t.action?.run();
						toasts.dismiss(t.id, false);
					}}>{t.action.label}</button
				>
			{/if}
			<button
				class="x"
				aria-label={$_("toast.close")}
				onclick={(e) => {
					e.stopPropagation();
					toasts.dismiss(t.id, true);
				}}><X /></button
			>
		</div>
	{/each}
</div>

<style>
	.stack {
		position: fixed;
		/* 데스크톱 머리줄(36px) 바로 아래. Toasts는 .app 밖이라 --titlebar-height가 휴대폰 값을 못 받아 따로 둠 */
		top: calc(var(--safe-top, 0px) + 44px);
		left: 0;
		right: 0;
		margin: 0 auto;
		z-index: var(--z-toast);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		width: min(380px, calc(100vw - 32px));
		pointer-events: none;
	}
	.stack.narrow {
		top: calc(var(--safe-top, 0px) + 60px);
	}
	.stack.bottom {
		top: auto;
		bottom: calc(var(--safe-bottom, 0px) + 16px);
		/* 새 알림이 가장자리 쪽에 */
		flex-direction: column-reverse;
	}
	.stack.bottom.narrow {
		/* 휴대폰 아래 탐색 막대 위 */
		bottom: calc(var(--safe-bottom, 0px) + 72px);
	}
	.stack.pos-top-left,
	.stack.pos-bottom-left {
		right: auto;
		left: 16px;
		margin: 0;
	}
	.stack.pos-top-right,
	.stack.pos-bottom-right {
		left: auto;
		right: 16px;
		margin: 0;
	}
	@keyframes in-top {
		from {
			opacity: 0;
			transform: translateY(-6px);
		}
	}
	@keyframes in-bottom {
		from {
			opacity: 0;
			transform: translateY(6px);
		}
	}
	.toast {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface-solid, var(--surface));
		box-shadow: var(--shadow-lg);
		pointer-events: auto;
		animation: in-top var(--duration) var(--ease);
	}
	.bottom .toast {
		animation-name: in-bottom;
	}
	.toast.clickable {
		cursor: pointer;
	}
	.toast :global(.ic) {
		width: 18px;
		height: 18px;
		flex: none;
		margin-top: 1px;
	}
	.info :global(.ic) {
		color: var(--info);
	}
	.success :global(.ic) {
		color: var(--success);
	}
	.warning :global(.ic) {
		color: var(--warning);
	}
	.error {
		border-color: color-mix(in oklab, var(--danger) 35%, var(--border));
	}
	.error :global(.ic) {
		color: var(--danger);
	}
	.txt {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-sm);
	}
	.txt p {
		margin: 0;
	}
	.prog {
		width: 100%;
		height: 5px;
		accent-color: var(--text);
	}
	small {
		color: var(--text-faint);
		font-family: var(--font-mono);
		font-size: var(--text-xs);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
		max-height: 40vh;
		overflow: auto;
	}
	.act {
		border: none;
		background: none;
		color: var(--accent-text);
		font-weight: 600;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.x {
		display: grid;
		place-items: center;
		padding: 2px;
		border: none;
		background: none;
		color: var(--text-faint);
		cursor: pointer;
	}
	.x :global(svg) {
		width: 14px;
		height: 14px;
	}
</style>
