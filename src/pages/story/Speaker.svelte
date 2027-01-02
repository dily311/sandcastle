<script lang="ts">
	import { effectiveMessageLook } from "$/app/appearance.svelte";
	import type { Snippet } from "svelte";
	import type { HTMLAttributes } from "svelte/elements";
	import { useApp } from "$/app/state.svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Face from "$/ui/Face.svelte";

	/** One message: who says it, what they say, and small facts below. The `data-part` names are where themes take hold of it. */
	interface Props extends HTMLAttributes<HTMLElement> {
		person: Person | undefined;
		name?: string | null;
		number?: number | null;
		mine?: boolean;
		/** What is known about it in one line, for the themes that show it so. */
		log?: string;
		marks?: Snippet;
		tools?: Snippet;
		foot?: Snippet;
		children: Snippet;
	}
	let { person, name = person?.name, number = null, mine = false, log = "", marks, tools, foot, children, ...rest }: Props = $props();
	const app = useApp();
	const look = $derived(effectiveMessageLook(app.settings));
	const shape = $derived((person?.kind === "persona" ? look?.personaFace : look?.characterFace) ?? "circle");
	const face = $derived(person && shape !== "none" ? { person, shape } : null);
</script>

<article data-part="message" data-own={mine || undefined} class:faceless={!face} {...rest}>
	{#if name || face || tools}
		<header data-part="message-head">
			{#if face}<span class="face" data-part="message-face" data-label={name}><Face {...face} size="var(--size-avatar-large)" /></span>{/if}
			<span class="log" data-part="message-log" data-log={log}></span>
			{#if name}<b data-part="message-name">{name}</b>{/if}
			{#if number !== null}<span class="quiet" data-part="message-id" title={t("entry.number", { number: String(number) })}><i>#</i>{number}</span>{/if}
			<span class="marks" data-part="message-marks">{@render marks?.()}</span>
			<span class="actions" data-part="message-actions">{@render tools?.()}</span>
		</header>
	{/if}
	<div class="body" data-part="message-body">{@render children()}</div>
	{#if foot}<footer data-part="message-foot">{@render foot()}</footer>{/if}
</article>

<style>
	article {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		min-width: 0;
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--size-avatar-large);
	}
	.face {
		display: contents;
	}
	b {
		overflow: hidden;
		font: var(--text-body-strong);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	i {
		font-style: normal;
	}
	.quiet {
		flex: none;
		color: var(--color-text-faint);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	.log {
		display: none;
	}
	.marks {
		display: contents;
	}
	/* The last icon ends where the text ends. */
	.actions {
		--height-control: var(--height-action);
		display: flex;
		margin-right: calc(-1 * var(--bleed-icon));
		margin-left: auto;
	}
	.body {
		min-width: 0;
		padding-left: var(--space-indent);
	}
	footer {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		column-gap: var(--space-16);
		padding-left: var(--space-indent);
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	:global(:root[data-quiet]) :is(.actions, footer) {
		opacity: 0;
		pointer-events: none;
	}
	.actions,
	footer {
		transition: opacity var(--motion-panel) var(--ease-out);
	}
	.faceless > :is(.body, footer) {
		padding-left: 0;
	}

	/* A card for each message. */
	:global([data-messages="card"]) article {
		padding: var(--space-12) var(--space-16);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	:global([data-messages="card"]) article[data-own] {
		background-color: var(--color-accent-soft);
	}
	/* Bubbles, with one's own on the right. */
	:global([data-messages="bubble"]) .body {
		align-self: flex-start;
		max-width: 88%;
		margin-left: var(--space-indent);
		padding: var(--space-10) var(--space-16);
		border-radius: var(--radius-bubble);
		background-color: var(--color-bubble, var(--color-sunken));
	}
	:global([data-messages="bubble"]) .faceless > .body {
		margin-left: 0;
	}
	:global([data-messages="bubble"]) [data-own] > :is(header, footer) {
		flex-direction: row-reverse;
	}
	:global([data-messages="bubble"]) [data-own] > .body {
		align-self: flex-end;
		margin: 0 var(--space-indent) 0 0;
		background-color: var(--color-accent-soft);
	}
	:global([data-messages="bubble"]) [data-own] > footer {
		padding: 0 var(--space-indent) 0 0;
	}
	:global([data-messages="bubble"]) [data-own] .actions {
		margin: 0 auto 0 calc(-1 * var(--bleed-icon));
	}
	/* These themes have a ground of their own behind the bubbles. */
	:global([data-bubbles][data-messages="bubble"]) .body {
		background-color: var(--color-main);
	}
	:global([data-bubbles][data-messages="bubble"]) [data-own] > .body {
		background-color: var(--color-accent);
		color: var(--color-on-accent);
	}
</style>
