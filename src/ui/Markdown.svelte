<script lang="ts">
	import { effectiveMessageLook } from "$/app/appearance.svelte";
	import { mediaHtml } from "./external";
	import Frame from "./Frame.svelte";
	import { markdown, type Mark } from "./markdown";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";

	let { text }: { text: string } = $props();
	const app = useApp();
	const marks = $derived(markdown(text));
	/** Words in quotation marks stand apart only where the person asked for it. */
	const apart = $derived((effectiveMessageLook(app.settings)?.speech ?? "plain") !== "plain");
	const SAID = /(“[^”]+”|"[^"]+"|「[^」]+」|『[^』]+』)/;
</script>

{#snippet draw(marks: Mark[])}
	{#each marks as mark, i (i)}
		{#if mark.kind === "text"}{#if apart}{#each mark.text.split(SAID) as part, p (p)}{#if p % 2}<span data-part="said">{part}</span>{:else}{part}{/if}{/each}{:else}{mark.text}{/if}
		{:else if mark.kind === "break"}<br />
		{:else if mark.kind === "rule"}<hr />
		{:else if mark.kind === "code"}<code>{mark.text}</code>
		{:else if mark.kind === "media"}<Frame html={mediaHtml(mark.tag, mark.url, mark.alt)} title={mark.alt || t("story.picture")} />
		{:else if mark.kind === "pre"}<pre>{mark.text}</pre>
		{:else if mark.kind === "table"}
			<div class="table"><table><tbody>{#each mark.rows as row, r (r)}<tr>{@render draw(row)}</tr>{/each}</tbody></table></div>
		{:else if mark.kind === "list"}<svelte:element this={mark.ordered ? "ol" : "ul"}>{@render draw(mark.children)}</svelte:element>
		{:else}<svelte:element this={{ strong: "strong", em: "em", del: "del", paragraph: "p", heading: "h4", quote: "blockquote", item: "li", cell: "td" }[mark.kind]}>{@render draw(mark.children)}</svelte:element>{/if}
	{/each}
{/snippet}

<div class="text" data-part="theme-prose">{@render draw(marks)}</div>

<style>
	.text {
		font: var(--text-story);
		user-select: text;
	}
	.text :global(:is(p, ul, ol, blockquote, pre, h4, .table):not(:last-child)) {
		margin: 0 0 0.75em;
	}
	.text :global(:is(p, ul, ol, blockquote, pre, h4)) {
		margin: 0;
	}
	.text :global(em) {
		color: var(--color-text-soft);
	}
	.text :global(h4) {
		font-weight: var(--weight-strong);
	}
	.text :global(:is(ul, ol)) {
		padding-left: 1.5em;
	}
	.text :global(blockquote) {
		padding: var(--space-8) var(--space-12);
		border-radius: var(--radius-control);
		background: var(--color-sunken);
	}
	hr {
		width: var(--space-64);
		height: var(--stroke-thick);
		margin: var(--space-16) auto;
		border: 0;
		background: currentColor;
		opacity: var(--opacity-away);
	}
	code,
	pre {
		border-radius: var(--radius-small);
		background: var(--color-sunken);
		font: var(--text-code);
	}
	code {
		padding: 0.125em 0.375em;
	}
	pre {
		padding: var(--space-12);
		overflow-x: auto;
		white-space: pre-wrap;
	}
	.table {
		overflow-x: auto;
		touch-action: pan-x pan-y;
	}
	.table :global(td) {
		padding: var(--space-4) var(--space-12) var(--space-4) 0;
		vertical-align: top;
	}
	.table :global(tr:first-child) {
		font-weight: var(--weight-strong);
	}
</style>
