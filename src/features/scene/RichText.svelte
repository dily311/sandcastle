<script lang="ts">
	import { renderMarkdown } from "$shared/html/markdown";

	let { text, allowHtml = false }: { text: string; allowHtml?: boolean } = $props();

	const html = $derived(renderMarkdown(text, { allowHtml }));
</script>

<div class="md sc-md">{@html html}</div>

<style>
	.md {
		overflow-wrap: anywhere;
		font-family: var(--font-text, var(--font-sans));
	}
	.md :global(p) {
		margin: 0;
	}
	.md :global(p + p),
	.md :global(p + ul),
	.md :global(p + ol),
	.md :global(ul + p),
	.md :global(ol + p) {
		margin-top: 0.6em;
	}
	.md :global(em) {
		color: var(--text-muted);
	}
	.md :global(q) {
		quotes: none;
		color: var(--text);
	}
	.md :global(del) {
		color: var(--text-faint);
	}
	.md :global(code) {
		padding: 1px 5px;
		border-radius: var(--radius-sm);
		background: var(--surface-2);
		font-family: var(--font-mono, monospace);
		font-size: 0.9em;
	}
	.md :global(pre) {
		margin: 0.6em 0;
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		overflow-x: auto;
		white-space: pre;
		font-family: var(--font-mono, monospace);
		font-size: var(--text-sm);
	}
	.md :global(pre code) {
		padding: 0;
		background: none;
		font-size: inherit;
	}
	.md :global(table) {
		display: block;
		max-width: 100%;
		margin: 0.6em 0;
		overflow-x: auto;
		border-collapse: collapse;
		font-size: var(--text-sm);
	}
	.md :global(th),
	.md :global(td) {
		padding: var(--space-1) var(--space-3);
		border: 1px solid var(--border);
		vertical-align: top;
	}
	.md :global(th) {
		background: var(--surface-2);
		font-weight: 600;
	}
	.md :global(h1),
	.md :global(h2),
	.md :global(h3),
	.md :global(h4),
	.md :global(h5),
	.md :global(h6) {
		margin: 0.9em 0 0.4em;
		line-height: 1.35;
		font-size: var(--text-md, 1em);
	}
	.md :global(h1) {
		font-size: var(--text-xl, 1.3em);
	}
	.md :global(h2) {
		font-size: var(--text-lg);
	}
	.md :global(ul),
	.md :global(ol) {
		margin: 0.4em 0;
		padding-left: 1.4em;
	}
	.md :global(li + li) {
		margin-top: 0.2em;
	}
	.md :global(li:has(> .task)) {
		list-style: none;
		margin-left: -1.2em;
	}
	.md :global(.task) {
		color: var(--text-muted);
	}
	.md :global(blockquote) {
		margin: 0.5em 0;
		padding-left: var(--space-3);
		border-left: 3px solid var(--border-strong);
		color: var(--text-muted);
	}
	.md :global(hr) {
		margin: var(--space-3) 0;
		border: none;
		border-top: 1px solid var(--border);
	}
	.md :global(img) {
		max-width: 100%;
	}
	.md :global(.html-link) {
		text-decoration: underline;
		color: var(--accent-text, var(--accent));
	}
</style>
