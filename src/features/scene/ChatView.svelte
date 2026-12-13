<script lang="ts">
	import { tick } from "svelte";
	import { _ } from "svelte-i18n";
	import { PanelLeft, Send, Square } from "@lucide/svelte";
	import { EmptyState, IconButton, Textarea } from "$shared/ui";
	import MessageItem from "./MessageItem.svelte";
	import RichText from "./RichText.svelte";
	import StorySidebar from "./StorySidebar.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import { sceneStore, type SceneStore } from "./sceneStore.svelte";

	let { store = sceneStore }: { store?: SceneStore } = $props();

	let showList = $state(true);
	let draft = $state("");
	let composing = false;

	const activeStory = $derived(store.activeStory);
	const activeLive = $derived(store.activeLive);

	let scroller: HTMLDivElement | undefined = $state();
	let stick = true;

	function onscroll() {
		if (!scroller) return;
		stick = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
	}

	async function scrollToEnd(force = false) {
		await tick();
		if (scroller && (force || stick)) {
			scroller.scrollTop = scroller.scrollHeight;
		}
	}

	$effect(() => {
		void store.activeStoryId;
		stick = true;
		void scrollToEnd(true);
	});

	$effect(() => {
		void store.events.length;
		void activeLive?.body;
		void Boolean(activeLive);
		void scrollToEnd();
	});

	function send() {
		if (!activeStory || store.streaming) return;
		const text = draft.trim();
		if (!text) return;
		draft = "";
		stick = true;
		store.send(text);
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Enter" || e.shiftKey || e.isComposing || composing) return;
		e.preventDefault();
		send();
	}
</script>

<div class="chat sc-chat" class:no-list={!showList}>
	{#if showList}
		<StorySidebar
			stories={store.stories}
			activeStoryId={store.activeStoryId}
			onopen={(id) => store.selectStory(id)}
			onclose={() => (showList = false)}
		/>
	{/if}

	<section class="reader">
		{#if !showList}
			<div class="list-open">
				<IconButton label={$_("scene.openListAria")} size="sm" variant="soft" onclick={() => (showList = true)}>
					<PanelLeft />
				</IconButton>
			</div>
		{/if}

		<div class="scroll sc-chat-scroll" bind:this={scroller} {onscroll}>
			{#if !activeStory}
				<EmptyState title={$_("scene.noStorySelectedTitle")} description={$_("scene.noStorySelectedDesc")} />
			{:else}
				<article class="text sc-chat-log">
					{#if !store.events.length && !activeLive}
						<p class="empty">{$_("scene.emptySceneHint")}</p>
					{/if}
					{#each store.events as event (`${event.story}:${event.seq}`)}
						<MessageItem {event} />
					{/each}

					{#if activeLive}
						{@const liveInitial = (activeLive.actor.name.trim()[0] ?? "?").toUpperCase()}
						<div class="block ai sc-msg sc-msg-ai sc-msg-live">
							<div class="msg-main">
								<div class="who sc-msg-head">
									<span class="avatar sc-avatar" aria-hidden="true">
										<span class="initial">{liveInitial}</span>
									</span>
									<div class="who-meta">
										<b class="sc-msg-name">{activeLive.actor.name}</b>
										<span class="stamp">{$_("scene.generatingStamp")}</span>
									</div>
								</div>
								<div class="msg-contents">
									{#if activeLive.body}
										<RichText text={activeLive.body} />
									{:else}
										<div class="typing"><TypingIndicator /></div>
									{/if}
								</div>
							</div>
						</div>
					{/if}
				</article>
			{/if}
		</div>

		<div class="composer sc-composer">
			<form
				class="write"
				onsubmit={(e) => {
					e.preventDefault();
					send();
				}}
			>
				<Textarea
					class="sc-input"
					bind:value={draft}
					rows={1}
					autosize
					maxRows={8}
					placeholder={$_("scene.inputPlaceholder")}
					aria-label={$_("scene.inputAria")}
					disabled={!activeStory}
					{onkeydown}
					oncompositionstart={() => (composing = true)}
					oncompositionend={() => (composing = false)}
				/>
				{#if store.streaming}
					<IconButton label={$_("scene.stopGenAria")} variant="solid" onclick={() => store.cancel()}>
						<Square />
					</IconButton>
				{:else}
					<IconButton
						class="sc-send-button"
						label={$_("scene.sendAria")}
						variant="solid"
						type="submit"
						disabled={!activeStory || !draft.trim()}
					>
						<Send />
					</IconButton>
				{/if}
			</form>
		</div>
	</section>
</div>

<style>
	.chat {
		display: grid;
		grid-template-columns: 280px minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
	}
	.chat.no-list {
		grid-template-columns: minmax(0, 1fr);
	}
	.reader {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		background: var(--surface);
		position: relative;
	}
	.list-open {
		position: absolute;
		top: var(--space-3);
		left: var(--space-3);
		z-index: var(--z-float);
	}
	.scroll {
		flex: 1;
		overflow: auto;
		position: relative;
		z-index: 1;
	}
	.text {
		max-width: var(--page-reading);
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-10);
		font-size: 15.5px;
		line-height: 1.85;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.empty {
		padding: var(--space-10) 0;
		text-align: center;
		color: var(--text-faint);
	}
	.block {
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
	}
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.who {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.avatar {
		position: relative;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex: none;
		width: 24px;
		height: 24px;
		border-radius: 50%;
		background: var(--accent-soft);
		color: var(--accent-text);
		font-size: var(--text-xs);
		font-weight: 700;
		overflow: hidden;
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
	}
	.who b {
		white-space: nowrap;
	}
	.stamp {
		color: var(--text-faint);
	}
	.typing {
		padding: var(--space-2) 0;
	}
	.composer {
		position: relative;
		z-index: 1;
		display: flex;
		flex-direction: column;
		max-width: var(--page-narrow);
		width: 100%;
		margin: 0 auto;
		max-height: min(60dvh, 560px);
		overflow-y: auto;
		overscroll-behavior: contain;
	}
	.write {
		display: flex;
		align-items: flex-end;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-4) var(--space-4);
	}
	.write :global(.textarea),
	.write :global(textarea) {
		flex: 1;
	}
	.write :global(textarea) {
		resize: none;
		border-radius: var(--radius-lg);
	}
</style>
