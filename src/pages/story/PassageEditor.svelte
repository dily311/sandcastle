<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { opened } from "$/ui/overlays";

	/** Changes only the words that were picked, over the place where they stand. */
	let { text, box, within, onsave, onclose }: { text: string; box: DOMRect; within: HTMLElement; onsave: (text: string) => void; onclose: () => void } = $props();
	let draft = $state(untrack(() => text));
	const EDGE = 8;
	const NARROWEST = 280;

	function place(form: HTMLElement) {
		form.showPopover?.();
		const column = within.getBoundingClientRect();
		const width = Math.min(Math.max(box.width, NARROWEST) + EDGE * 4, column.width - EDGE * 2, window.innerWidth - EDGE * 2);
		form.style.width = `${width}px`;
		form.style.left = `${Math.max(EDGE, Math.min(box.left - EDGE * 2, window.innerWidth - width - EDGE))}px`;
		// The keyboard of a phone comes up over the words.
		const fit = () => {
			const view = window.visualViewport;
			const [top, height] = [view?.offsetTop ?? 0, view?.height ?? window.innerHeight];
			form.style.top = `${Math.max(top + EDGE, Math.min(box.top - EDGE * 2, top + height - form.offsetHeight - EDGE))}px`;
		};
		const area = form.querySelector("textarea")!;
		area.focus();
		area.setSelectionRange(draft.length, draft.length);
		fit();
		const grown = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
		grown?.observe(form);
		window.visualViewport?.addEventListener("resize", fit);
		const forget = opened(onclose);
		return () => {
			grown?.disconnect();
			window.visualViewport?.removeEventListener("resize", fit);
			forget();
		};
	}
	function save() {
		if (draft === text) return onclose();
		onsave(draft);
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.isComposing) return;
		if (e.key === "Escape") {
			e.preventDefault();
			e.stopPropagation();
			onclose();
		} else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
			e.preventDefault();
			save();
		}
	}
</script>

<form class="sc-edge" data-region="popover" data-selection popover="manual" aria-label={t("pick.edit")} {@attach place} onsubmit={e => (e.preventDefault(), save())}>
	<textarea class="sc-field" bind:value={draft} aria-label={t("pick.words")} {onkeydown}></textarea>
	<div><Button onclick={onclose}>{t("common.cancel")}</Button><Button look="primary" type="submit">{t("common.save")}</Button></div>
</form>

<style>
	form {
		--edge-shadow: var(--shadow-popover);
		position: fixed;
		inset: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		margin: 0;
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-card);
		animation: sc-pop var(--motion-enter) var(--ease-out);
	}
	textarea {
		width: 100%;
		max-height: 40vh;
		padding: var(--space-8);
		border: 0;
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text);
		font: var(--text-story);
		field-sizing: content;
		resize: none;
	}
	div {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
