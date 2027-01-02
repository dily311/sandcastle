<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";
	import { opened } from "./overlays";
	import { useStage } from "./stage.svelte";

	let { title, wide = false, full = false, bare = false, explicitClose = false, onclose, children }: { title: string; wide?: boolean; full?: boolean; /** Nothing but what is given: no title, no button to close it. */ bare?: boolean; /** Ignore backdrop, Escape and implicit app back dismissal. */ explicitClose?: boolean; onclose: () => void; children: Snippet } = $props();
	const id = $props.id();
	/** Inside a window with several screens, this is its next screen. */
	const stage = useStage();
	const level = stage?.depth ?? 0;
	let dialog = $state<HTMLDialogElement>();

	function open(element: HTMLDialogElement) {
		element.showModal();
		// The first thing to do in it, not the button that closes it.
		if (!element.querySelector("[autofocus]")) element.querySelector<HTMLElement>(".body > :not(header) :is(input, textarea, select, button):enabled, .body > :is(input, textarea, select, button):enabled")?.focus();
		return opened(() => { if (!explicitClose) element.close(); });
	}
	function enter(element: HTMLElement) {
		const before = document.activeElement as HTMLElement | null;
		const close = () => onclose();
		const leave = stage!.enter(element, close);
		const forget = opened(close);
		if (!window.matchMedia("(pointer: coarse)").matches) (element.querySelector<HTMLElement>(".step > :not(header) :is(input, textarea, select, button):enabled, .step > :is(input, textarea, select, button):enabled") ?? element).focus();
		return () => {
			forget();
			leave();
			before?.focus({ preventScroll: true });
		};
	}
</script>

{#if stage}
<div class="layer" role="dialog" tabindex="-1" inert={stage.depth > level + 1} aria-labelledby="{id}-title" {@attach enter}>
	<div class="step" class:broad={wide || full || bare}>
		<header>{#if !stage.narrow}<IconButton icon="back" label={t("nav.back")} onclick={onclose} />{/if}<h2 id="{id}-title">{title}</h2></header>
		{@render children()}
	</div>
</div>
{:else}
<dialog bind:this={dialog} class="sc-over" class:wide class:full class:bare data-region="popover" {@attach open} aria-labelledby={bare ? undefined : `${id}-title`} aria-label={bare ? title : undefined} {onclose} oncancel={e => { if (explicitClose) e.preventDefault(); }} onclick={e => !explicitClose && e.target === e.currentTarget && e.currentTarget.close()}>
	<div class="body">
		{#if !bare}<header><h2 id="{id}-title">{title}</h2><IconButton icon="close" label={t("common.close")} onclick={() => dialog?.close()} /></header>{/if}
		{@render children()}
	</div>
</dialog>
{/if}

<style>
	header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
		min-height: var(--height-control);
		margin-right: calc(-1 * var(--bleed-icon));
	}
	dialog {
		width: min(var(--width-dialog), calc(100vw - var(--space-32)));
		max-height: calc(100dvh - var(--safe-top) - var(--safe-bottom) - var(--space-32));
		margin: auto;
		padding: 0;
		border: 0;
		border-radius: var(--radius-dialog);
		box-shadow: var(--shadow-popover);
		animation: sc-pop var(--motion-enter) var(--ease-out);
	}
	.wide {
		width: min(var(--width-form), calc(100vw - var(--space-32)));
	}
	.full {
		width: min(var(--width-wide), calc(100vw - var(--space-32)));
	}
	/* A small phone gets a sheet from below. */
	:global(:root[data-size="small"]) dialog {
		width: 100%;
		max-width: none;
		max-height: calc(100% - var(--keyboard) - var(--space-24));
		margin: auto 0 var(--keyboard);
		padding-bottom: var(--safe-bottom);
		border-radius: var(--radius-dialog) var(--radius-dialog) 0 0;
		animation-name: sc-sheet;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-20);
	}
	.layer {
		position: absolute;
		z-index: var(--layer-drawer);
		inset: 0;
		overflow-y: auto;
		overscroll-behavior: contain;
		outline: 0;
		background-color: var(--color-background);
	}
	.step {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		max-width: calc(var(--width-dialog) + var(--space-page) * 2);
		padding: 0 var(--space-page) calc(var(--space-32) + var(--safe-bottom));
	}
	.broad {
		max-width: none;
	}
	.step > header {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		justify-content: flex-start;
		min-height: calc(var(--height-control) + var(--space-12));
		margin-right: 0;
		background-color: var(--color-background);
	}
	.step > header > :global(button) {
		margin-left: calc(-1 * var(--bleed-icon));
	}
	.step h2 {
		font: var(--text-body-strong);
	}
	/* Stays at its place while what it shows grows and shrinks. */
	.bare {
		width: min(var(--width-story), calc(100vw - var(--space-32)));
		margin-top: 12vh;
	}
	.bare > .body {
		gap: 0;
		padding: 0;
	}
	h2 {
		font: var(--text-section);
	}
</style>
