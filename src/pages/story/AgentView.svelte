<script lang="ts">
	import { onMount } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Menu from "$/ui/Menu.svelte";
	import NameDialog from "$/ui/NameDialog.svelte";
	import Picker from "$/ui/Picker.svelte";
	import { isSlash, quickButtons } from "$/app/slash/commands";
	import QuickReplyBar from "$/app/slash/QuickReplyBar.svelte";
	import { useApp } from "$/app/state.svelte";
	import { ask, askAgain, stateOf, talksOf } from "./agentTalks.svelte";

	/** Questions about the story, in place of the story itself. Neither they nor the answers become part of it. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const chats = $derived(app.library.of("agent_chat", "story", story.id).toSorted((a, b) => Number(BigInt(b.updatedAtMs) - BigInt(a.updatedAtMs))));
	const NEW = "";
	/** Null follows the newest one. */
	let picked = $state<string | null>(null);
	const chat = $derived(picked === NEW ? undefined : (chats.find(c => c.id === picked) ?? chats[0]));
	const talks = $derived(talksOf(chat));
	const status = $derived(stateOf(chat?.id) ?? stateOf(story.id));
	const choice = $derived(app.generation(story.id));
	const buttons = $derived(quickButtons(app, story.id).filter(b => !isSlash(b.message)));
	let text = $state("");
	let field = $state<HTMLTextAreaElement>();
	let renaming = $state(false);

	async function submit(question = text.trim()) {
		if (!question || status === "waiting" || !choice) return;
		if (question === text.trim()) text = "";
		const id = await ask(app, story.id, chat?.id, question);
		if (id) picked = id;
	}
	const leave = () => void app.agents.delete(story.id);
	// What stood behind the command is asked at once, and only once.
	onMount(() => {
		const question = app.agents.get(story.id);
		field?.focus();
		if (!question) return;
		app.agents.set(story.id, "");
		picked = NEW;
		if (choice) void submit(question);
		else text = question;
	});
	function onkeydown(e: KeyboardEvent) {
		if (e.key === "Escape" && !e.isComposing) return leave();
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || window.matchMedia("(pointer: coarse)").matches) return;
		e.preventDefault();
		void submit();
	}
	const toEnd = (list: HTMLElement) => {
		void [talks.length, status, chat?.id];
		list.scrollTop = list.scrollHeight;
	};
</script>

<div class="agent">
	<div class="top">
		<Button onclick={leave}><Icon name="back" small />{t("agent.back")}</Button>
		<div class="which"><Picker label={t("agent.chats")} value={chat?.id ?? NEW} options={[...(chat ? [] : [{ value: NEW, label: t("agent.new") }]), ...chats.map(c => ({ value: c.id, label: c.name }))]} onchange={id => (picked = id)} /></div>
		<IconButton icon="plus" label={t("agent.new")} disabled={!chat} onclick={() => (picked = NEW)} />
		{#if chat}
			{@const now = chat}
			<Menu
				label={t("agent.menu")}
				items={[
					{ label: t("stories.rename"), icon: "edit", run: () => (renaming = true) },
					{ label: t("stories.deleteConfirm"), icon: "trash", danger: true, separated: true, disabled: status === "waiting", run: () => ((picked = null), void app.library.remove(now.id)) },
				]}
			/>
		{/if}
	</div>
	<div class="list" role="log" aria-label={t("side.agent")} {@attach toEnd}>
		{#each talks as talk, i (i)}
			<div class="bubble" class:own={talk.own}><span class="sr-only">{t(talk.own ? "agent.me" : "side.agent")}: </span><Markdown text={talk.text} /></div>
		{:else}
			<EmptyState icon="ask" title={t("agent.empty")} body={t("agent.emptyBody")} />
		{/each}
		{#if status === "waiting"}<p role="status">{t("agent.waiting")}</p>
		{:else if chat && (status === "failed" || talks.at(-1)?.own)}
			{@const id = chat.id}
			<div class="failed" role="alert">{t("agent.failed")}<Button onclick={() => askAgain(app, story.id, id)}>{t("story.again")}</Button></div>
		{/if}
	</div>
	{#if buttons.length}<QuickReplyBar {buttons} disabled={status === "waiting" || !choice} onpress={b => (b.send ? void submit(b.message) : (text = text.trim() ? `${text}\n${b.message}` : b.message))} />{/if}
	<form class="sc-edge" data-region="composer" onsubmit={e => (e.preventDefault(), void submit())}>
		<textarea bind:this={field} rows="1" aria-label={t("agent.ask")} placeholder={t(choice ? "agent.ask" : "story.noProvider")} disabled={!choice} bind:value={text} {onkeydown}></textarea>
		<IconButton icon="send" label={t("story.send")} type="submit" disabled={!text.trim() || status === "waiting" || !choice} />
	</form>
</div>
{#if renaming && chat}
	{@const now = chat}
	<NameDialog title={t("stories.rename")} label={t("providers.name")} value={now.name} onsave={name => ((renaming = false), void app.library.save(now, { name }))} onclose={() => (renaming = false)} />
{/if}

<style>
	/* As wide as the story it stands in for. */
	.agent {
		--height-bar: calc(var(--space-32) + var(--space-8) + var(--safe-top));
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-8);
		width: 100%;
		max-width: calc(var(--width-story) + var(--space-page) * 2);
		min-height: 0;
		margin: 0 auto;
		padding: var(--height-bar) var(--space-page) var(--space-16);
	}
	.top {
		display: flex;
		align-items: center;
		gap: var(--space-8);
	}
	.top > :global(button:last-of-type) {
		margin-right: calc(-1 * var(--bleed-icon));
	}
	.which {
		flex: 1;
		min-width: 0;
	}
	.list {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-12);
		min-height: 0;
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
	}
	/* A few words stand right above the field. */
	.list > .bubble:first-child {
		margin-top: auto;
	}
	.bubble {
		align-self: flex-start;
		max-width: 90%;
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-bubble) var(--radius-bubble) var(--radius-bubble) var(--radius-small);
		background-color: var(--color-input);
		overflow-wrap: anywhere;
	}
	.own {
		align-self: flex-end;
		border-radius: var(--radius-bubble) var(--radius-bubble) var(--radius-small) var(--radius-bubble);
		background-color: var(--color-selected);
		color: var(--color-on-selected);
	}
	p {
		color: var(--color-text-soft);
	}
	.failed {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-8);
		color: var(--color-danger-text);
		font: var(--text-caption);
	}
	form {
		display: flex;
		align-items: flex-end;
		gap: var(--space-4);
		padding: var(--space-8);
		border-radius: var(--radius-card);
		--edge-shadow: var(--shadow-composer);
	}
	textarea {
		flex: 1;
		min-width: 0;
		max-height: var(--height-composer-max);
		padding: var(--space-6) var(--space-8);
		outline: 0;
		resize: none;
		field-sizing: content;
	}
</style>
