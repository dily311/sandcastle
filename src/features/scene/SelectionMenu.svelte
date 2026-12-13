<script lang="ts">
	import { Bookmark, Copy } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { toasts } from "$shared/stores/toast.svelte";
	import { NOT_BODY } from "./highlight";
	import { extractRangeBlocks, type CardBlock } from "./selectionText";

	interface Props {
		scroller: HTMLElement | undefined;
		disabled?: boolean;
		onbookmark?: (seq: number, text: string) => Promise<void> | void;
	}
	let { scroller, disabled = false, onbookmark }: Props = $props();

	let bar = $state<{ x: number; y: number; text: string; blocks: CardBlock[]; seq: number } | null>(null);
	const inMeta = (n: Element | null) => !!n?.closest(NOT_BODY);

	function pickedText(): { text: string; blocks: CardBlock[]; seq: number; rect: DOMRect } | null {
		const sel = window.getSelection();
		if (!sel || sel.isCollapsed || !sel.rangeCount) return null;
		const el = (n: Node | null) => (n instanceof Element ? n : (n?.parentElement ?? null));
		if (el(sel.anchorNode)?.closest("textarea, input, [contenteditable='true']")) return null;
		const block =
			el(sel.anchorNode)?.closest<HTMLElement>("[id^=msg-]") ??
			el(sel.focusNode)?.closest<HTMLElement>("[id^=msg-]");
		if (!block || !scroller?.contains(block)) return null;
		const seq = Number(block.dataset.no);
		if (!Number.isFinite(seq)) return null;
		const range = sel.getRangeAt(0);
		const blocks = extractRangeBlocks(block, range, inMeta);
		const text = blocks
			.filter((b): b is { kind: "text"; text: string } => b.kind === "text")
			.map((b) => b.text)
			.join("\n");
		return blocks.length ? { text, blocks, seq, rect: range.getBoundingClientRect() } : null;
	}

	const coarse = typeof matchMedia !== "undefined" && matchMedia("(pointer: coarse)").matches;
	const dockBottom = () => coarse || (typeof window !== "undefined" && window.innerWidth <= 900);
	let dragging = false;
	let selTimer: ReturnType<typeof setTimeout> | undefined;

	function showForSelection() {
		if (dragging || disabled) return;
		const p = pickedText();
		if (!p || (p.rect.width === 0 && p.rect.height === 0)) {
			bar = null;
			return;
		}
		const x = Math.min(Math.max(p.rect.left + p.rect.width / 2, 72), window.innerWidth - 72);
		const above = p.rect.top > 56;
		const y = above ? p.rect.top - 8 : p.rect.bottom + 8;
		bar = { x, y, text: p.text, blocks: p.blocks, seq: p.seq };
	}

	function scheduleShow(delay: number) {
		clearTimeout(selTimer);
		selTimer = setTimeout(showForSelection, delay);
	}

	$effect(() => {
		const el = scroller;
		if (!el) return;
		const down = (e: PointerEvent) => {
			if ((e.target as Element | null)?.closest(".sel-bar")) return;
			dragging = true;
			clearTimeout(selTimer);
			if (e.button === 0) bar = null;
		};
		const up = () => {
			if (!dragging) return;
			dragging = false;
			scheduleShow(coarse ? 450 : 60);
		};
		const change = () => {
			if (dragging) return;
			const sel = window.getSelection();
			if (!sel || sel.isCollapsed) {
				bar = null;
				return;
			}
			if (coarse) scheduleShow(450);
		};
		const onContext = () => {
			bar = null;
		};
		const onScroll = () => {
			bar = null;
		};
		document.addEventListener("pointerdown", down, { passive: true });
		document.addEventListener("pointerup", up, { passive: true });
		document.addEventListener("pointercancel", up, { passive: true });
		document.addEventListener("selectionchange", change);
		el.addEventListener("contextmenu", onContext);
		el.addEventListener("scroll", onScroll, { passive: true });
		return () => {
			clearTimeout(selTimer);
			document.removeEventListener("pointerdown", down);
			document.removeEventListener("pointerup", up);
			document.removeEventListener("pointercancel", up);
			document.removeEventListener("selectionchange", change);
			el.removeEventListener("contextmenu", onContext);
			el.removeEventListener("scroll", onScroll);
		};
	});

	async function bookmarkSelection() {
		const m = bar;
		bar = null;
		if (!m || !m.text || !onbookmark) return;
		await onbookmark(m.seq, m.text);
		window.getSelection()?.removeAllRanges();
	}

	async function copySelection() {
		const m = bar;
		bar = null;
		if (!m?.text) return;
		try {
			await navigator.clipboard.writeText(m.text);
			toasts.show({ tone: "success", message: $_("scene.msgItem.copiedToast") });
		} catch {
			toasts.error($_("scene.msgItem.copyFailedToast"));
		}
		window.getSelection()?.removeAllRanges();
	}
</script>

{#if bar && !disabled}
	{@const docked = dockBottom()}
	<div
		class="sel-bar"
		class:docked
		role="toolbar"
		aria-label={$_("textCard.selToolbarAria")}
		style={docked ? undefined : `left: ${bar.x}px; top: ${bar.y}px;`}
	>
		{#if bar.text && onbookmark}
			<button type="button" onmousedown={(e) => e.preventDefault()} onclick={() => void bookmarkSelection()}>
				<Bookmark size={13} /><span>{$_("textCard.selBookmark")}</span>
			</button>
		{/if}
		{#if bar.text}
			<button type="button" onmousedown={(e) => e.preventDefault()} onclick={() => void copySelection()}>
				<Copy size={13} /><span>{$_("scene.msgItem.copyMenu")}</span>
			</button>
		{/if}
	</div>
{/if}

<style>
	.sel-bar {
		position: fixed;
		transform: translate(-50%, -100%);
		z-index: var(--z-popover, 600);
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 3px;
		border: 1px solid var(--border-strong);
		border-radius: var(--radius-md);
		background: var(--surface);
		box-shadow: var(--shadow-md, 0 4px 16px rgba(0, 0, 0, 0.2));
	}
	.sel-bar.docked {
		left: 50%;
		top: auto;
		bottom: calc(16px + env(safe-area-inset-bottom));
		transform: translateX(-50%);
		padding: 6px 8px;
		gap: 6px;
		border-radius: 999px;
		box-shadow: var(--shadow-lg, 0 8px 24px rgba(0, 0, 0, 0.28));
	}
	.sel-bar.docked button {
		padding: 6px 12px;
		font-size: var(--text-sm);
		border-radius: 999px;
	}
	.sel-bar button {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 4px 8px;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
		white-space: nowrap;
	}
	.sel-bar button:hover {
		background: var(--surface-hover);
	}
</style>
