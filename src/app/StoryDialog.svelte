<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Select from "$/ui/Select.svelte";
	import { useApp } from "./state.svelte";

	/** Renames `story`, or starts a new one without it. */
	let { story, onclose }: { story?: Story; onclose: () => void } = $props();
	const app = useApp();
	const personas = $derived(app.people.filter(p => p.kind === "persona"));
	let title = $state(untrack(() => story?.title ?? ""));
	let persona = $state(untrack(() => personas[0]?.id ?? ""));
	let busy = $state(false);

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (busy || !title.trim()) return;
		busy = true;
		const done = story ? await app.rename(story.id, title.trim()) : await app.create(title.trim(), persona || null);
		busy = false;
		if (done) onclose();
	}
</script>

<Dialog title={t(story ? "stories.rename" : "stories.new")} {onclose}>
	<form onsubmit={save}>
		<label>{t("stories.title")}<input type="text" maxlength="200" bind:value={title} /></label>
		{#if !story}
			<div class="field">
				<span aria-hidden="true">{t("story.persona")}</span>
				<Select
					label={t("story.persona")}
					value={persona}
					options={[...personas.map(p => ({ value: p.id, label: p.name })), { value: "", label: t("story.nobody") }]}
					onchange={id => (persona = id)}
				/>
			</div>
		{/if}
		<div class="actions">
			<Button onclick={onclose}>{t("common.cancel")}</Button>
			<Button look="primary" type="submit" disabled={busy || !title.trim()}>{t(story ? "common.save" : "stories.create")}</Button>
		</div>
	</form>
</Dialog>

<style>
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	label,
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	input {
		min-height: 2.5rem;
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-primary);
		font-size: var(--fs-body);
	}
	.field :global(select) {
		width: 100%;
		height: 2.5rem;
		background: var(--bg-sunken);
		color: var(--text-primary);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
