<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";

	/** Asks before something that takes away. `body` says how much goes. */
	let { title, body, action, busy = false, danger = true, onconfirm, onclose, children }: { title: string; body?: string; action: string; busy?: boolean; danger?: boolean; onconfirm: () => void; onclose: () => void; children?: Snippet } = $props();
</script>

<Dialog {title} size="xs" {onclose}>
	{#if body}<p>{body}</p>{/if}
	{@render children?.()}
	<footer>
		<Button look="text" onclick={onclose}>{t("common.cancel")}</Button>
		<Button look={danger ? "confirm" : "primary"} disabled={busy} onclick={onconfirm}>{action}</Button>
	</footer>
</Dialog>

<style>
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	footer {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-15);
	}
</style>
