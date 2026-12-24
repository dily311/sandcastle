<script lang="ts">
	import type { Snippet } from "svelte";

	/** One line of a list: a picture, a name, a smaller line, and what can be done with it at the right. */
	let { title, detail, href, current = false, picture, mark, tools, onclick }: { title: string; detail?: string; href?: string; current?: boolean; picture?: Snippet; /** After the name. */ mark?: Snippet; tools?: Snippet; onclick?: (e: MouseEvent) => void } = $props();
</script>

<div class="row" class:current>
	<svelte:element this={href ? "a" : "button"} class="open" type={href ? undefined : "button"} {href} role={href ? undefined : "button"} aria-current={current ? "page" : undefined} {onclick}>
		{@render picture?.()}
		<span class="words"><span class="title">{title}</span>{#if detail}<small>{detail}</small>{/if}</span>
		{@render mark?.()}
	</svelte:element>
	{#if tools}<span class="tools">{@render tools()}</span>{/if}
</div>

<style>
	.row {
		display: flex;
		align-items: center;
		border-radius: var(--radius-item);
		transition: background var(--motion-fast);
	}
	.row:hover {
		background: var(--bg-hover);
	}
	.current,
	.current:hover {
		background: var(--bg-active);
	}
	.open {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		min-height: var(--row-height);
		padding: var(--space-1) var(--space-2);
		border: 0;
		border-radius: var(--radius-item);
		background: transparent;
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.open > :global(svg) {
		color: var(--text-secondary);
	}
	.words {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.title,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.current .title {
		font-weight: var(--fw-control);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.tools {
		display: inline-flex;
		flex-shrink: 0;
	}
	@media (hover: hover) {
		.row:not(:hover, :focus-within, .current) .tools:not(:has([aria-expanded="true"])) {
			width: 0;
			overflow: hidden;
			opacity: 0;
		}
	}
</style>
