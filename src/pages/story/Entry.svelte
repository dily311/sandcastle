<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import { CAUGHT_UP } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Markdown from "$/ui/Markdown.svelte";
	import Speaker from "./Speaker.svelte";

	let { event, mine, time }: { event: StoryEvent; mine: boolean; time: boolean } = $props();
	const app = useApp();
	const actor = $derived(app.person(event.actorId));
	const name = $derived(actor?.name ?? event.actorName);
	const at = $derived(new Date(Number(event.atMs)));
</script>

{#if time}
	<p class="time"><Icon name="clock" small /><time datetime={at.toISOString()}>{at.toLocaleString(language(), { dateStyle: "long", timeStyle: "short" })}</time>{#if event.place} · {event.place}{/if}</p>
{/if}
{#if event.kind === "transition"}
	<p class="transition">{event.body}</p>
{:else if event.kind === CAUGHT_UP}
	<p class="told">{t("cast.caughtUpLine", { name: name ?? "" })}</p>
{:else if event.channel !== "scene"}
	<section class="phone">
		<Icon name="phone" />
		<div><b>{name ?? t("nav.phone")}</b><Markdown text={event.body} /></div>
	</section>
{:else}
	<section class:mine>
		<Speaker person={actor} {name}><div class="body"><Markdown text={event.body} /></div></Speaker>
	</section>
{/if}

<style>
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
