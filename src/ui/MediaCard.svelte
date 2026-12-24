<script lang="ts">
	import type { Snippet } from "svelte";
	import { held } from "./press";
	import Menu, { type MenuItem } from "./Menu.svelte";

	/** A picture with its name under it. The menu also opens with the right button or a long press. */
	interface Props {
		title: string;
		/** Up to two lines. */
		detail?: string;
		/** A last short line, such as when it was. */
		note?: string;
		href?: string;
		chosen?: boolean;
		menu?: { label: string; items: MenuItem[] };
		picture: Snippet;
		/** Lies on the picture, at its lower right. */
		mark?: Snippet;
		/** A button on the picture, at its upper right. */
		corner?: Snippet;
		onclick?: (e: MouseEvent) => void;
	}
	let { title, detail, note, href, chosen, menu, picture, mark, corner, onclick }: Props = $props();
	const id = $props.id();
	let opened = $state<ReturnType<typeof Menu>>();
</script>

<li oncontextmenu={e => opened?.onContext(e, true)} {@attach held((x, y) => opened?.openAt(x, y))}>
	<div class="picture" class:chosen>{@render picture()}{#if mark}<span class="mark">{@render mark()}</span>{/if}</div>
	<div class="foot">
		<!-- Its press covers the whole card. -->
		<svelte:element this={href ? "a" : "button"} class="open" type={href ? undefined : "button"} role={href ? undefined : "button"} {href} aria-labelledby={id} aria-pressed={href ? undefined : chosen} draggable="false" {onclick}>
			<span class="title" {id}>{title}</span>
			{#if detail}<small class="detail">{detail}</small>{/if}
			{#if note}<small>{note}</small>{/if}
		</svelte:element>
		{#if menu}<span class="more"><Menu bind:this={opened} look="small" icon="dots" label={menu.label} items={menu.items} /></span>{/if}
	</div>
	{#if corner}<span class="corner">{@render corner()}</span>{/if}
</li>

<style>
	li {
		position: relative;
		min-width: 0;
		-webkit-touch-callout: none;
	}
	.picture {
		position: relative;
		overflow: hidden;
		border-radius: var(--radius-md);
	}
	.picture :global(img) {
		transition: transform var(--motion-fast);
	}
	li:has(.open:hover) .picture :global(img) {
		transform: scale(1.04);
	}
	.chosen {
		outline: 2px solid var(--text-secondary);
		outline-offset: 2px;
	}
	.foot {
		display: flex;
		align-items: flex-start;
		padding: var(--space-2) 0 0 var(--content-inset);
	}
	.open {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-05);
		min-width: 0;
		padding: 0 var(--content-inset) 0 0;
		border: 0;
		outline: 0;
		background: transparent;
		text-align: left;
	}
	.foot:has(.more) .open {
		padding-right: 0;
	}
	.open::after {
		position: absolute;
		inset: 0;
		border-radius: var(--radius-md);
		content: "";
	}
	.open:focus-visible::after {
		outline: 2px solid var(--focus-ring);
		outline-offset: 2px;
	}
	.title,
	small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.title {
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		line-height: var(--control-height-sm);
	}
	small {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.detail {
		display: -webkit-box;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		white-space: normal;
	}
	.more,
	.corner {
		position: relative;
		z-index: 1;
		display: flex;
	}
	.corner {
		position: absolute;
		top: var(--space-1);
		right: var(--space-1);
	}
	.corner :global([aria-pressed="true"] svg) {
		overflow: visible;
		stroke: var(--on-photo);
	}
	.mark {
		position: absolute;
		right: var(--space-2);
		bottom: var(--space-2);
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		height: 1.5rem;
		padding: 0 var(--space-2);
		border-radius: var(--radius-pill);
		background: var(--on-photo-button-hover);
		color: var(--on-photo);
		font-size: var(--fs-badge);
		font-weight: var(--fw-medium);
	}
</style>
