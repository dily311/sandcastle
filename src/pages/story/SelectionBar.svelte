<script lang="ts">
	import { markColors, type Bookmark, type MarkColor } from "$/app/marks.svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import PillMenu from "$/ui/PillMenu.svelte";
	import { paint, selected, type Passage } from "./passages";

	interface Props {
		within: HTMLElement;
		/** Null where nothing may be marked. */
		marks: { find: (p: Passage) => Bookmark | undefined; add: (p: Passage) => Promise<Bookmark | null>; color: (mark: Bookmark, color: MarkColor) => void; remove: (mark: Bookmark) => void } | null;
		/** Puts other words in place of the picked ones. Null where nothing may be changed. */
		onfix: ((p: Passage, words: string) => void) | null;
		oncard: (p: Passage) => void;
		oncopy: (text: string) => void;
	}
	/** Shows up at words that were picked, with what can be done with them. */
	let { within, marks, onfix, oncard, oncopy }: Props = $props();
	const coarse = window.matchMedia("(pointer: coarse)").matches;
	/** Long enough for the handles of a phone to settle. */
	const PAUSE = coarse ? 450 : 60;
	let passage = $state.raw<Passage | null>(null);
	/** What the pill has turned into. */
	let fixing = $state<string | null>(null);
	let marked = $state<string | null>(null);
	const mark = $derived(marked !== null && passage ? marks?.find(passage) : undefined);
	const busy = $derived(fixing !== null || marked !== null);

	function close() {
		passage = fixing = marked = null;
	}
	$effect(() => {
		if (passage && busy) paint("picked", { picked: marked === null ? [passage.range] : [] });
		return () => paint("picked", {});
	});
	$effect(() => {
		let timer: ReturnType<typeof setTimeout>;
		let down = false;
		const look = () => {
			clearTimeout(timer);
			timer = setTimeout(() => !down && !busy && (passage = selected(within)), PAUSE);
		};
		const press = (e: PointerEvent) => {
			if (e.target instanceof Element && e.target.closest("[data-pill]")) return;
			down = true;
			close();
		};
		const lift = () => {
			down = false;
			look();
		};
		const change = () => {
			if (busy) return;
			if (window.getSelection()?.isCollapsed) passage = null;
			else if (!down) look();
		};
		document.addEventListener("pointerdown", press);
		document.addEventListener("pointerup", lift);
		document.addEventListener("pointercancel", lift);
		document.addEventListener("selectionchange", change);
		within.addEventListener("scroll", close, { passive: true });
		return () => {
			clearTimeout(timer);
			document.removeEventListener("pointerdown", press);
			document.removeEventListener("pointerup", lift);
			document.removeEventListener("pointercancel", lift);
			document.removeEventListener("selectionchange", change);
			within.removeEventListener("scroll", close);
		};
	});
	const unselect = () => window.getSelection()?.removeAllRanges();
	function use(action: (p: Passage) => void) {
		const now = passage;
		close();
		unselect();
		if (now) action(now);
	}
	function fix() {
		fixing = passage!.text;
		unselect();
	}
	async function paintMark() {
		const now = passage!;
		const kept = marks!.find(now) ?? (await marks!.add(now));
		if (passage !== now || !kept) return;
		marked = kept.id;
		unselect();
	}
	const keep = (e: Event) => e.preventDefault();
</script>

{#if passage}
	{@const now = passage}
	<PillMenu label={t("pick.label")} box={now.box} below={coarse && !busy} onclose={close}>
		{#if fixing !== null}
			<form
				onsubmit={e => {
					e.preventDefault();
					const words = fixing!;
					use(p => words !== p.text && onfix!(p, words));
				}}
			>
				<!-- svelte-ignore a11y_autofocus -->
				<input autofocus aria-label={t("pick.fix")} bind:value={fixing} />
				<IconButton icon="close" label={t("common.cancel")} onclick={close} />
				<span class="done"><IconButton icon="check" label={t("common.save")} type="submit" disabled={!fixing.trim()} /></span>
			</form>
		{:else if marked !== null}
			{#each markColors as color (color)}
				<button type="button" class="color" aria-label={t(`theme.${color}`)} title={t(`theme.${color}`)} aria-pressed={mark?.color === color} onpointerdown={keep} onclick={() => mark && marks!.color(mark, color)}><span style:background="var(--mark-{color})"></span></button>
			{/each}
			<button type="button" aria-label={t("entry.unbookmark")} title={t("entry.unbookmark")} onpointerdown={keep} onclick={() => (mark && marks!.remove(mark), close())}><Icon name="bookmarkOff" small /></button>
		{:else}
			<button type="button" onpointerdown={keep} onclick={() => use(p => oncopy(p.text))}><Icon name="copy" small />{t("entry.copy")}</button>
			{#if onfix}<button type="button" onpointerdown={keep} onclick={fix}><Icon name="edit" small />{t("pick.fix")}</button>{/if}
			<button type="button" onpointerdown={keep} onclick={() => use(oncard)}><Icon name="card" small />{t("entry.card")}</button>
			{#if marks}<button type="button" onpointerdown={keep} onclick={paintMark}><Icon name="bookmark" small />{t("entry.bookmark")}</button>{/if}
		{/if}
	</PillMenu>
{/if}

<style>
	form {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		padding-left: var(--space-3);
	}
	input {
		width: min(16rem, 55vw);
		border: 0;
		outline: 0;
		background: transparent;
		font-family: var(--font-story);
		font-size: var(--fs-field);
	}
	form :global(button) {
		border-radius: var(--radius-round);
	}
	.done :global(button),
	.done :global(button:hover:enabled) {
		background: var(--accent);
		color: var(--accent-contrast);
	}
	.color {
		justify-content: center;
		width: 2.25rem;
	}
	.color span {
		flex-shrink: 0;
		width: 1.25rem;
		height: 1.25rem;
		border-radius: var(--radius-round);
	}
	.color[aria-pressed="true"] {
		background: var(--bg-active);
	}
</style>
