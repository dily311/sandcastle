<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import { CAUGHT_UP } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { attachmentsOf } from "./timeline.svelte";
	import Speaker from "./Speaker.svelte";

	/** `addition` is more of the same entry, still being written. */
	let { event, mine, time, marked = false, addition = null }: { event: StoryEvent; mine: boolean; time: boolean; marked?: boolean; addition?: string | null } = $props();
	const app = useApp();
	const actor = $derived(app.person(event.actorId));
	const name = $derived(actor?.name ?? event.actorName);
	const pictures = $derived(attachmentsOf(event));
	const at = $derived(new Date(Number(event.atMs)));
</script>

{#if time}
	<p class="time"><Icon name="clock" small /><time datetime={at.toISOString()}>{at.toLocaleString(language(), { dateStyle: "long", timeStyle: "short" })}</time>{#if event.place} · {event.place}{/if}</p>
{/if}
{#if event.kind === "transition"}
	<p class="transition" class:marked data-seq={event.seq}>{event.body}</p>
{:else if event.kind === CAUGHT_UP}
	<p class="told" class:marked data-seq={event.seq}>{t("cast.caughtUpLine", { name: name ?? "" })}</p>
{:else if event.channel !== "scene"}
	<section class="phone" class:marked data-seq={event.seq}>
		<Icon name="phone" />
		<div><b>{name ?? t("nav.phone")}</b><Markdown text={event.body} /></div>
	</section>
{:else}
	<section class:mine class:marked data-seq={event.seq}>
		<Speaker person={actor} {name}><div class="body"><Markdown text={addition ? `${event.body} ${addition}` : event.body} /></div>
			{#if pictures.length}<div class="pictures">{#each pictures as sha, i (i)}<Picture sha256={sha} />{/each}</div>{/if}
		</Speaker>
	</section>
{/if}

<style>
	.marked {
		border-radius: var(--radius-sm);
		animation: found 2s ease-out;
	}
	@keyframes found {
		0%,
		50% {
			outline: 2px solid var(--focus-ring);
			outline-offset: 0.5rem;
		}
		100% {
			outline: 2px solid transparent;
			outline-offset: 0.5rem;
		}
	}
	.time {
		display: flex;
		align-self: center;
		align-items: center;
		gap: 0.375rem;
		padding: 0.25rem 0.625rem;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
	}
	.mine .body {
		width: fit-content;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--accent-soft);
	}
	.pictures {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.pictures :global(img) {
		max-width: min(100%, 16rem);
		max-height: 16rem;
		border-radius: var(--radius-sm);
	}
	.phone {
		display: flex;
		gap: var(--space-3);
		width: fit-content;
		max-width: 27rem;
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
	}
	.told {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-align: center;
	}
	.transition {
		padding: var(--space-3) 0;
		font-weight: var(--fw-bold);
		text-align: center;
	}
</style>
