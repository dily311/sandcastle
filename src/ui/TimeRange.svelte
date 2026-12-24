<script lang="ts">
	import { untrack } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "./Button.svelte";
	import Dialog from "./Dialog.svelte";

	/** A start and an end, asked for together. */
	let { title, start, end, onsave }: { title: string; start: string; end: string; onsave: (start: string, end: string) => void } = $props();
	let open = $state(false);
	let from = $state(untrack(() => start));
	let to = $state(untrack(() => end));
</script>

<Button aria-label={`${title}: ${t("time.range", { start, end })}`} onclick={() => ((from = start), (to = end), (open = true))}>{t("time.range", { start, end })}</Button>
{#if open}
	<Dialog {title} size="xs" onclose={() => (open = false)}>
		<form
			onsubmit={e => {
				e.preventDefault();
				open = false;
				if (from !== start || to !== end) onsave(from, to);
			}}
		>
			<label>{t("time.start")}<input type="time" required bind:value={from} /></label>
			<label>{t("time.end")}<input type="time" required bind:value={to} /></label>
			<footer><Button look="text" onclick={() => (open = false)}>{t("common.cancel")}</Button><Button look="primary" type="submit">{t("common.save")}</Button></footer>
		</form>
	</Dialog>
{/if}

<style>
	form {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: var(--space-4) var(--space-3);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 0.3125rem;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	input {
		width: 100%;
		height: var(--field-height);
		padding: 0 var(--content-inset);
		border: 1px solid var(--edge);
		border-radius: var(--radius-sm);
		background: var(--field);
		color: var(--text-primary);
		font-size: var(--fs-field);
	}
	footer {
		display: flex;
		grid-column: 1 / -1;
		justify-content: flex-end;
		gap: var(--space-15);
	}
</style>
