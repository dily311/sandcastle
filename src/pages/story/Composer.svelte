<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import AddCast from "$/app/AddCast.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import ModelDialog from "./ModelDialog.svelte";

	interface Props {
		story: Story;
		writing: boolean;
		/** Who answers. Everyone when null. */
		target: string | null;
		send: (text: string) => Promise<boolean>;
		stop: () => Promise<void>;
	}
	let { story, writing, target = $bindable(), send, stop }: Props = $props();
	const app = useApp();
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const choice = $derived(app.generation(story.id));
	let text = $state(untrack(() => app.unsent.get(story.id) ?? ""));
	let choosing = $state(false);
	let field = $state<HTMLTextAreaElement>();

	$effect(() => {
		app.unsent.set(story.id, text);
	});
	async function submit() {
		if (writing) return;
		const sent = text;
		text = "";
		if (!(await send(sent.trim())) && !text) text = sent;
	}
	function onkeydown(e: KeyboardEvent) {
		// Enter also finishes a Korean syllable, and on a phone it is the only way to a new line.
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || window.matchMedia("(pointer: coarse)").matches) return;
		e.preventDefault();
		void submit();
	}
</script>

<div class="composer">
	{#if !choice}
		<div class="missing"><p>{t("story.noProvider")}</p><Button look="primary" onclick={() => app.router.go({ page: "settings", tab: "providers", item: "new" })}>{t("providers.add")}</Button></div>
	{:else if !cast.length}
		<div class="missing"><p>{t("story.noCast")}</p><AddCast {story} /></div>
	{:else}
		<form
			onsubmit={e => {
				e.preventDefault();
				void submit();
			}}
		>
			<textarea bind:this={field} bind:value={text} rows="1" aria-label={t("story.input")} placeholder={t("story.input")} {onkeydown}></textarea>
			<div class="tools">
				<IconButton icon="general" label={t("story.model")} onclick={() => (choosing = true)} />
				{#if cast.length > 1}
					<Select label={t("story.target")} value={target ?? ""} options={[{ value: "", label: t("story.everyone") }, ...cast.map(p => ({ value: p.id, label: p.name }))]} onchange={id => (target = id || null)} />
				{:else}
					<span class="model">{choice.model}</span>
				{/if}
				{#if writing}
					<Button onclick={stop}>{t("story.stop")}</Button>
				{:else}
					<!-- The keyboard stays open for the next line. -->
					<Button look="primary" type="submit" onpointerdown={e => document.activeElement === field && e.preventDefault()}>{t(text.trim() ? "story.send" : "story.continue")}<span class="arrow"><Icon name="up" small /></span></Button>
				{/if}
			</div>
		</form>
	{/if}
</div>
{#if choosing}<ModelDialog {story} onclose={() => (choosing = false)} />{/if}

<style>
	.composer {
		flex-shrink: 0;
		width: 100%;
		max-width: calc(var(--narrative-max-width) + 2 * var(--space-5));
		margin: 0 auto;
		padding: 0 var(--space-5) var(--space-4);
	}
	form,
	.missing {
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
	}
	form {
		padding: var(--space-2);
	}
	form:focus-within {
		outline: 2px solid var(--bg-active);
	}
	.missing {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	textarea {
		display: block;
		width: 100%;
		max-height: 11rem;
		padding: var(--space-1) var(--space-2);
		border: 0;
		outline: 0;
		background: transparent;
		font-family: var(--font-story);
		line-height: 1.6;
		resize: none;
		field-sizing: content;
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.tools > :global(button) {
		flex-shrink: 0;
	}
	.tools > :global(button:not([aria-label])) {
		min-height: 2.25rem;
		margin-left: auto;
		padding: 0 var(--space-4);
		white-space: nowrap;
	}
	.tools > :global(button.plain:not([aria-label])) {
		background: var(--bg-active);
	}
	.tools :global(select) {
		min-width: 0;
		background: transparent;
	}
	.model {
		min-width: 0;
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.arrow {
		display: inline-flex;
		color: var(--accent-icon);
	}
	@media (max-width: 900px) {
		.composer {
			padding: 0 var(--space-3) var(--space-2);
		}
	}
</style>
