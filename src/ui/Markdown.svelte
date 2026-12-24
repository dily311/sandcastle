<script lang="ts">
	import { faceOfLines } from "./lines";
	import { isLine, markdown, type Mark } from "./markdown";

	let { text }: { text: string } = $props();
	const marks = $derived(markdown(text));
	const face = faceOfLines();
</script>

{#snippet draw(marks: Mark[])}
	{#each marks as mark, i (i)}
		{#if mark.kind === "text"}{mark.text}
		{:else if mark.kind === "said"}<span class="said">{mark.text}</span>
		{:else if mark.kind === "break"}<br />
		{:else if mark.kind === "rule"}<hr />
		{:else if mark.kind === "code"}<code>{mark.text}</code>
		{:else if mark.kind === "pre"}<pre>{mark.text}</pre>
		{:else if mark.kind === "table"}
			<div class="table"><table><tbody>{#each mark.rows as row, r (r)}<tr>{@render draw(row)}</tr>{/each}</tbody></table></div>
		{:else if mark.kind === "list"}<svelte:element this={mark.ordered ? "ol" : "ul"}>{@render draw(mark.children)}</svelte:element>
		{:else if mark.kind === "paragraph" && face && isLine(mark.children)}<p class="line">{@render face()?.()}<span>{@render draw(mark.children)}</span></p>
		{:else}<svelte:element this={{ strong: "strong", em: "em", del: "del", paragraph: "p", heading: "h4", quote: "blockquote", item: "li", cell: "td" }[mark.kind]}>{@render draw(mark.children)}</svelte:element>{/if}
	{/each}
{/snippet}

<div class="text">{@render draw(marks)}</div>

<style>
	.text {
		font-family: var(--font-story);
		font-size: var(--fs-story);
		line-height: var(--lh-story);
		user-select: text;
	}
	.text :global(:is(p, ul, ol, blockquote, pre, h4, .table):not(:last-child)) {
		margin: 0 0 var(--space-25);
	}
	.text :global(:is(p, ul, ol, blockquote, pre, h4)) {
		margin: 0;
	}
	.line {
		display: flex;
		align-items: center;
		gap: var(--space-3);
	}
	.said {
		color: var(--voice, inherit);
	}
	.text :global(em) {
		color: var(--text-secondary);
	}
	.text :global(h4) {
		font-weight: var(--fw-medium);
	}
	.text :global(:is(ul, ol)) {
		padding-left: 1.5em;
	}
	.text :global(blockquote) {
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	hr {
		width: 4rem;
		height: 2px;
		margin: var(--space-4) auto;
		border: 0;
		background: currentColor;
		opacity: 0.2;
	}
	code,
	pre {
		border-radius: 0.25rem;
		background: var(--bg-sunken);
		font-family: var(--font-mono);
		font-size: 0.875em;
	}
	code {
		padding: 0.125em 0.375em;
	}
	pre {
		padding: var(--space-3);
		overflow-x: auto;
		white-space: pre-wrap;
	}
	.table {
		overflow-x: auto;
		touch-action: pan-x pan-y;
	}
	.table :global(td) {
		padding: var(--space-1) var(--space-3) var(--space-1) 0;
		vertical-align: top;
	}
	.table :global(tr:first-child) {
		font-weight: var(--fw-bold);
	}
</style>
