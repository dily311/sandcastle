<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Thumb from "$/ui/Thumb.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import { chapterNotesOf } from "./people";
	import { createChronicle } from "./side/chronicle.svelte";
	import { useApp } from "./state.svelte";

	/** Puts what happened in a story into what its people remember on the persona's own phone. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	/** It is always sent, so it has to stay short. */
	const LONGEST = 2000;
	const people = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	let picked = $state(untrack(() => app.castOf(story.id)));
	let written = $state<Record<string, string>>(untrack(() => Object.fromEntries(Object.entries(chapterNotesOf(story).summaries).map(([seq, s]) => [seq, s.text.trim()]))));
	const chapters = $derived(chronicle.sections.filter(s => s.entries.length));
	const missing = $derived(chapters.filter(s => !written[s.seq]));
	let own = $state<string | null>(null);
	const text = $derived(own ?? chapters.map(s => written[s.seq]).filter(Boolean).join("\n\n"));
	let busy = $state(false);

	async function ask() {
		const choice = app.generation(story.id);
		if (!choice) return;
		busy = true;
		try {
			for (const { seq } of missing) written[seq] = (await app.commands.chapterSummarizeV1(story.id, seq, choice.profile.id, choice.model)).trim();
			own = null;
		} catch (error) {
			showError(t("chapters.askFailed"), error);
		}
		busy = false;
	}
	async function submit(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		const told = await app.tellDaily(story, picked, text.trim());
		busy = false;
		if (!told) return;
		showInfo(t("tell.done"));
		onclose();
	}
</script>

<Dialog title={t("tell.title")} {onclose}>
	<form onsubmit={submit}>
		<p>{t("tell.help")}</p>
		<textarea rows="8" aria-label={t("tell.text")} placeholder={t("tell.placeholder")} bind:value={() => text, next => (own = next)}></textarea>
		<div class="line">
			{#if missing.length && app.generation(story.id)}<Button disabled={busy} onclick={ask}>{t(busy ? "chapters.asking" : "tell.ask", { count: String(missing.length) })}</Button>{/if}
			<small class:over={text.length > LONGEST}>{text.length} / {LONGEST}</small>
		</div>
		<fieldset>
			<legend>{t("tell.who")}</legend>
			{#each people as person (person.id)}<label><input type="checkbox" value={person.id} bind:group={picked} /><Thumb {person} size="1.75rem" />{person.name}</label>{/each}
		</fieldset>
		<Button look="primary" type="submit" disabled={busy || !text.trim() || text.length > LONGEST || !picked.length}>{t("tell.go")}</Button>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	p,
	legend,
	small {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	textarea {
		width: 100%;
		padding: var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--field);
		font-size: var(--fs-secondary);
		line-height: 1.6;
		resize: vertical;
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	small {
		margin-left: auto;
		font-variant-numeric: tabular-nums;
	}
	.over {
		color: var(--danger);
	}
	fieldset {
		display: flex;
		flex-direction: column;
		margin: 0;
		padding: 0;
		border: 0;
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 2.5rem;
	}
</style>
