<script lang="ts">
	import type { Snippet } from "svelte";

	/** One line of a list: a picture, a name, a smaller line, and what can be done with it at the right. */
	interface Props {
		title: string;
		detail?: string;
		/** `row` is one line of words, `face` stands beside a round picture, and `media` beside a cover. */
		size?: "row" | "face" | "media";
		href?: string;
		current?: boolean;
		picture?: Snippet;
		/** After the name, such as when it was. */
		mark?: Snippet;
		/** Hidden until the row is pointed at, except where a finger does the pointing. */
		tools?: Snippet;
		/** Always in sight. */
		kept?: boolean;
		onclick?: (e: MouseEvent) => void;
	}
	let { title, detail, size = "row", href, current = false, picture, mark, tools, kept = false, onclick }: Props = $props();
</script>

<div class="row {size}" class:current class:kept>
	<svelte:element this={href ? "a" : "button"} class="open" type={href ? undefined : "button"} {href} role={href ? undefined : "button"} aria-current={current ? "page" : undefined} {onclick}>
		{@render picture?.()}
		<span class="words"><span class="title">{title}</span>{#if detail}<small>{detail}</small>{/if}</span>
		{#if mark}<span class="mark">{@render mark()}</span>{/if}
	</svelte:element>
	{#if tools}<span class="tools">{@render tools()}</span>{/if}
</div>

<style>
	.row {
		display: flex;
		align-items: center;
		border-radius: var(--radius-sm);
		transition: background var(--motion-fast);
	}
	.row:hover {
		background: var(--bg-hover);
	}
	/* The softer words would not stand out from these. */
	.row:is(:hover, .current) :is(small, .mark) {
		color: var(--text-primary);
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
		border-radius: inherit;
		background: transparent;
		font-size: var(--fs-secondary);
		text-align: left;
	}
	.face,
	.media {
		border-radius: var(--radius-item);
	}
	.face .open,
	.media .open {
		gap: var(--content-inset);
		min-height: var(--list-row-height);
		padding: var(--space-1) var(--content-inset);
	}
	.media .open {
		gap: var(--space-35);
		min-height: var(--media-row-height);
	}
	.face .title,
	.media .title {
		font-weight: var(--fw-control);
	}
	.media .title {
		font-weight: var(--fw-medium);
	}
	.mark {
		display: inline-flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-3);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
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
	.kept:is(.face, .media) .tools {
		margin-right: calc(var(--content-inset) + var(--bare-shift));
	}
	@media (hover: hover) {
		.row:not(.kept, :hover, :focus-within, .current) .tools:not(:has([aria-expanded="true"])) {
			width: 0;
			overflow: hidden;
			opacity: 0;
		}
	}
</style>
