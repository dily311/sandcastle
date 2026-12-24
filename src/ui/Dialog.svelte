<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import { opened } from "./overlays";
	import { pull } from "./pull";

	interface Props {
		title: string;
		size?: "xs" | "sm" | "md" | "lg" | "xl";
		/** Takes the whole height it may have. The content then scrolls by itself. */
		tall?: boolean;
		/** Something was written here, so only the close button gives it up. */
		keep?: boolean;
		onclose: () => void;
		/** Beside the title. */
		actions?: Snippet;
		children: Snippet;
	}
	let { title, size = "sm", tall = false, keep = false, onclose, actions, children }: Props = $props();
	const id = $props.id();
	let dialog = $state<HTMLDialogElement>();

	function turnAway() {
		if (keep) dialog?.style.removeProperty("translate");
		else dialog?.close();
	}
	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(turnAway);
	}
	const head = pull(() => (dialog && getComputedStyle(dialog).getPropertyValue("--sheet") ? dialog : undefined), turnAway);
</script>

<dialog bind:this={dialog} class={size} class:tall {@attach open} aria-labelledby="{id}-title" {onclose} oncancel={e => keep && e.target === e.currentTarget && e.preventDefault()} onclick={e => e.target === e.currentTarget && turnAway()}>
	<header {...head}>
		<h2 id="{id}-title">{title}</h2>
		{@render actions?.()}
		<IconButton icon="close" label={t("common.closeDialog")} onclick={() => dialog?.close()} />
	</header>
	<div class="body">{@render children()}</div>
</dialog>

<style>
	dialog {
		width: min(var(--modal-sm), calc(100vw - 2 * var(--space-4)));
		max-height: 86dvh;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--bg-raised);
		box-shadow: var(--shadow-modal);
		color: var(--text-primary);
		/* What people fill in stands out from the window. */
		--field: var(--bg-field);
		--surface: var(--bg-raised);
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
	}
	.xs {
		width: min(var(--modal-xs), calc(100vw - 2 * var(--space-4)));
	}
	.md {
		width: min(var(--modal-md), calc(100vw - 2 * var(--space-4)));
	}
	.lg {
		width: min(var(--modal-lg), calc(100vw - 2 * var(--space-4)));
	}
	.xl {
		width: min(var(--modal-xl), calc(100vw - 2 * var(--space-4)));
	}
	.tall {
		height: min(86dvh, var(--dialog-height, 42.5rem));
	}
	dialog::backdrop {
		background: var(--overlay);
	}
	header {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-3) var(--space-1) var(--space-5);
	}
	h2 {
		flex: 1;
		min-width: 0;
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-medium);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-height: 0;
		padding: var(--space-2) var(--space-5) var(--space-5);
		overflow-y: auto;
	}
	.tall .body {
		flex: 1;
	}
	@media (max-width: 900px) {
		dialog,
		.md,
		.lg,
		.xl {
			--sheet: 1;
			inset: auto 0 0;
			width: 100%;
			max-width: none;
			max-height: calc(92dvh - var(--keyboard));
			margin: 0 0 var(--keyboard);
			padding-bottom: var(--safe-bottom);
			border-radius: var(--radius-sheet) var(--radius-sheet) 0 0;
		}
		dialog[open] {
			animation: rise var(--motion-sheet);
		}
		@keyframes rise {
			from {
				transform: translateY(100%);
			}
		}
		.tall {
			height: 92dvh;
		}
		header {
			position: relative;
			padding-top: var(--space-5);
			touch-action: none;
		}
		header::before {
			position: absolute;
			top: var(--space-2);
			left: calc(50% - 1.125rem);
			width: 2.25rem;
			height: 0.25rem;
			border-radius: var(--radius-pill);
			background: var(--bg-active);
			content: "";
		}
	}
</style>
