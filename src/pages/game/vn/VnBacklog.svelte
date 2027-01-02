<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { plain } from "$/app/side/moments";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import TalkLine from "$/pages/story/TalkLine.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import type { Player } from "../player.svelte";

	/** What was read so far. Pressing a line goes back to it. */
	let { story, timeline, player, onclose }: { story: Story; timeline: Timeline; player: Player; onclose: () => void } = $props();
	const app = useApp();
	const toEnd = (list: HTMLElement) => void (list.scrollTop = list.scrollHeight);
</script>

<Dialog title={t("game.log")} wide {onclose}>
	<div class="log" {@attach toEnd}>
		{#if timeline.hasMore}<Button onclick={() => timeline.older()}>{t("game.older")}</Button>{/if}
		{#each player.lines as { seq, at, talk } (seq)}
			{@const event = timeline.events[at]}
			{#if talk}<TalkLine {story} {talk} {seq} />
			{:else}
				<button type="button" class="sc-press" onclick={() => (player.goTo(seq), onclose())}>{#if event.actorId}<b>{app.person(event.actorId)?.name ?? event.actorName}</b>{/if}<span>{plain(event.body)}</span></button>
			{/if}
		{/each}
	</div>
</Dialog>

<style>
	.log {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		max-height: 60vh;
		overflow-y: auto;
	}
	button {
		display: grid;
		gap: var(--space-4);
		padding: var(--space-8);
		border-radius: var(--radius-control);
		font: var(--text-body);
		text-align: left;
	}
	b {
		font: var(--text-body-strong);
	}
	span {
		color: var(--color-text-soft);
	}
</style>
