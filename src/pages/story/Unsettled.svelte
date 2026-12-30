<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { stripTags } from "$/app/side/moments";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Speaker from "./Speaker.svelte";
	import Thoughts from "./Thoughts.svelte";
	import type { Timeline } from "./timeline.svelte";

	/** Replies that are not part of the story yet: one that stopped, ones held back, and drafts nobody took. */
	let { timeline, writer }: { timeline: Timeline; writer: Person | undefined } = $props();
	const heldLabel = { commit_anyway: "story.useHeld", switch_to_original_swipe_and_continue: "story.heldSwitch", commit_as_new_reply: "story.heldNew", discard: "story.discard" } as const;
</script>

{#if timeline.live === null && timeline.stopped}
	{@const { status, error, text, thought } = timeline.stopped}
	<section role="group" aria-label={t("story.stopped")}>
		<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.dismiss()} /></span>
		{#if text || thought}<Speaker person={writer}>{#if thought}<Thoughts text={thought} ms={0} />{/if}{#if text}<Markdown text={stripTags(text, true)} />{/if}</Speaker>{/if}
		<p role="status">{status === "failed" ? `${t("story.failed")} ${explain(error)}` : t(status === "interrupted" ? "story.interrupted" : "story.stopped")}</p>
		<div>
			{#if text && timeline.stopped.keep}<Button onclick={() => timeline.keep()}>{t("story.keep")}</Button>{/if}
			<Button onclick={() => timeline.again()}>{t("story.again")}</Button>
			{#if text}<Button onclick={() => timeline.dismiss()}>{t("story.discard")}</Button>{/if}
		</div>
	</section>
{/if}
{#each timeline.drafts as draft (draft.id)}
	<section role="group" aria-label={t("story.held")}>
		<span class="close"><IconButton icon="close" label={t("common.close")} onclick={() => timeline.hide(draft)} /></span>
		<Markdown text={stripTags(draft.content)} />
		<p>{t("story.heldBody")}</p>
		<div>
			{#each timeline.heldActions(draft) as action (action)}<Button onclick={() => timeline.resolve(draft, action)}>{t(heldLabel[action])}</Button>{/each}
		</div>
	</section>
{/each}
{#each timeline.pending as waiting (waiting.requestId)}
	<section role="group" aria-label={t("compose.recovered")}>
		<p>{t("compose.recovered")}</p>
		<Markdown text={waiting.text} />
		<div>
			<Button onclick={() => timeline.takeDraft(waiting, true)}>{t("compose.recoveredUse")}</Button>
			<Button onclick={() => timeline.takeDraft(waiting, false)}>{t("story.discard")}</Button>
		</div>
	</section>
{/each}

<style>
	.close {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
	}
	section {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-16) var(--space-48) var(--space-16) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	section > p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	section > div:last-child {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
</style>
