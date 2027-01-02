<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { selected, type Passage } from "./passages";

	/** Shows up at words that were picked, with what can be done with them. */
	let { within, onedit, onbookmark, oncard, oncopy }: { within: HTMLElement; /** What changes these words, where they can be changed. */ onedit: (p: Passage) => (() => void) | null; onbookmark: ((p: Passage) => void) | null; oncard: (p: Passage) => void; oncopy: (text: string) => void } = $props();
	const coarse = window.matchMedia("(pointer: coarse)").matches;
	/** Long enough for the handles of a phone to settle. */
	const PAUSE = coarse ? 450 : 60;
	let passage = $state.raw<Passage | null>(null);

	$effect(() => {
		let timer: ReturnType<typeof setTimeout>;
		let down = false;
		const look = () => {
			clearTimeout(timer);
			timer = setTimeout(() => !down && (passage = selected(within)), PAUSE);
		};
		const press = (e: PointerEvent) => {
			if (e.target instanceof Element && e.target.closest("[data-selection]")) return;
			down = true;
			passage = null;
		};
		const lift = () => {
			down = false;
			look();
		};
		const change = () => {
			if (window.getSelection()?.isCollapsed) passage = null;
			else if (!down) look();
		};
		const hide = () => (passage = null);
		document.addEventListener("pointerdown", press);
		document.addEventListener("pointerup", lift);
		document.addEventListener("pointercancel", lift);
		document.addEventListener("selectionchange", change);
		within.addEventListener("scroll", hide, { passive: true });
		return () => {
			clearTimeout(timer);
			document.removeEventListener("pointerdown", press);
			document.removeEventListener("pointerup", lift);
			document.removeEventListener("pointercancel", lift);
			document.removeEventListener("selectionchange", change);
			within.removeEventListener("scroll", hide);
		};
	});
	function place(bar: HTMLElement) {
		bar.showPopover?.();
		const { box } = passage!;
		const EDGE = 8;
		const left = box.left + box.width / 2 - bar.offsetWidth / 2;
		bar.style.left = `${Math.max(EDGE, Math.min(left, window.innerWidth - bar.offsetWidth - EDGE))}px`;
		// A phone puts its own menu above the words.
		const above = !coarse && box.top - bar.offsetHeight - EDGE > 0;
		bar.style.top = `${Math.max(EDGE, Math.min(above ? box.top - bar.offsetHeight - EDGE : box.bottom + (coarse ? 4 : 1) * EDGE, window.innerHeight - bar.offsetHeight - EDGE))}px`;
	}
	function use(action: (p: Passage) => void) {
		const now = passage;
		passage = null;
		window.getSelection()?.removeAllRanges();
		if (now) action(now);
	}
</script>

{#if passage}
	{@const edit = onedit(passage)}
	<div data-part="inverse" data-selection role="toolbar" aria-label={t("pick.label")} popover="manual" {@attach place}>
		{#if edit}<button type="button" class="sc-press" onpointerdown={e => e.preventDefault()} onclick={() => use(edit)}><Icon name="edit" small />{t("pick.edit")}</button>{/if}
		{#if onbookmark}<button type="button" class="sc-press" onpointerdown={e => e.preventDefault()} onclick={() => use(onbookmark)}><Icon name="bookmark" small />{t("entry.bookmark")}</button>{/if}
		<button type="button" class="sc-press" onpointerdown={e => e.preventDefault()} onclick={() => use(oncard)}><Icon name="card" small />{t("entry.card")}</button>
		<button type="button" class="sc-press" onpointerdown={e => e.preventDefault()} onclick={() => use(p => oncopy(p.text))}><Icon name="copy" small />{t("entry.copy")}</button>
	</div>
{/if}

<style>
	div {
		--color-hover: color-mix(in srgb, var(--color-on-inverse) var(--mix-press), transparent);
		--color-pressed: color-mix(in srgb, var(--color-on-inverse) var(--mix-pressed), transparent);
		position: fixed;
		inset: auto;
		display: flex;
		margin: 0;
		padding: var(--space-4) var(--space-8);
		border: 0;
		border-radius: var(--radius-round);
		background-color: var(--color-inverse);
		box-shadow: var(--shadow-popover);
		color: var(--color-on-inverse);
	}
	button {
		display: inline-flex;
		align-items: center;
		gap: var(--space-6);
		min-height: var(--height-control);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		white-space: nowrap;
	}
</style>
