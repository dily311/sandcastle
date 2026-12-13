<script lang="ts">
	import type { Snippet } from "svelte";

	interface Props {
		title: string;
		desc?: string | null;
		meta?: string;
		image?: string | null;
		ratio?: string;
		imagePosition?: string;
		tint?: string | null;
		fallback?: Snippet;
		titleAfter?: Snippet;
		badges?: Snippet;
		footer?: Snippet;
		menu?: Snippet;
		selecting?: boolean;
		selected?: boolean;
		locked?: boolean;
		onclick: () => void;
		oncontextmenu?: (e: MouseEvent) => void;
	}
	let { title, desc, meta, image, ratio = "16 / 10", imagePosition, tint, fallback, titleAfter, badges, footer, menu, selecting = false, selected = false, locked = false, onclick, oncontextmenu }: Props = $props();

	function onkeydown(e: KeyboardEvent) {
		if (e.target !== e.currentTarget) return;
		if (e.key === "Enter" || e.key === " ") {
			e.preventDefault();
			onclick();
		}
	}
	const stop = (e: Event) => e.stopPropagation();
</script>

<div class="card" class:selected class:locked={selecting && locked} role="button" tabindex="0" aria-pressed={selecting ? selected : undefined} aria-label={title} {onclick} {onkeydown} {oncontextmenu}>
	<div class="media" class:tinted={!image && !!tint} style:aspect-ratio={ratio} style:--tint={tint}>
		{#if image}
			<img src={image} alt="" loading="lazy" style:object-position={imagePosition} />
		{:else if fallback}
			<span class="fb">{@render fallback()}</span>
		{/if}
		{#if selecting && !locked}<span class="check" aria-hidden="true">{selected ? "✓" : ""}</span>{/if}
	</div>
	<div class="body">
		<div class="titlerow">
			<span class="title-main">
				<b class="title" title={title}>{title}</b>
				{#if titleAfter}<span class="title-after">{@render titleAfter()}</span>{/if}
			</span>
			<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
			{#if menu && !selecting}<span class="menu" onclick={stop}>{@render menu()}</span>{/if}
		</div>
		{#if desc}<span class="desc">{desc}</span>{/if}
		{#if badges}<span class="badges">{@render badges()}</span>{/if}
		{#if meta}<span class="meta">{meta}</span>{/if}
	</div>
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	{#if footer}<div class="footer" onclick={stop}>{@render footer()}</div>{/if}
</div>

<style>
	.card {
		position: relative;
		display: flex;
		flex-direction: column;
		min-width: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		background: var(--surface);
		color: var(--text);
		overflow: hidden;
		cursor: pointer;
		-webkit-user-select: none;
		user-select: none;
		-webkit-touch-callout: none;
		transition:
			transform var(--duration-fast) var(--ease),
			border-color var(--duration-fast) var(--ease),
			box-shadow var(--duration-fast) var(--ease);
	}
	.card:hover {
		border-color: var(--border-strong);
		box-shadow: var(--shadow-md);
		transform: translateY(-2px);
	}
	.card:focus-visible {
		outline: 2px solid var(--focus-ring);
		outline-offset: 2px;
	}
	.card.selected {
		border-color: var(--accent);
		box-shadow: 0 0 0 2px var(--accent);
	}
	.card.locked {
		opacity: 0.45;
	}
	.media {
		position: relative;
		display: grid;
		place-items: center;
		width: 100%;
		background: linear-gradient(135deg, var(--accent-soft-hover), var(--bg-sunken));
		color: var(--text-muted);
		overflow: hidden;
	}
	.media.tinted {
		background:
			radial-gradient(circle at 50% 45%, color-mix(in oklab, var(--tint) 38%, transparent), transparent 70%),
			linear-gradient(160deg, color-mix(in oklab, var(--tint) 22%, var(--surface)), color-mix(in oklab, var(--tint) 8%, var(--bg-sunken)));
	}
	.media img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
		transition: transform 240ms var(--ease);
	}
	.card:hover .media img {
		transform: scale(1.03);
	}
	.fb {
		display: grid;
		place-items: center;
	}
	.fb :global(svg) {
		width: 32px;
		height: 32px;
	}
	.check {
		position: absolute;
		top: 8px;
		left: 8px;
		display: grid;
		place-items: center;
		width: 22px;
		height: 22px;
		border: 2px solid #fff;
		border-radius: 6px;
		background: rgb(0 0 0 / 0.35);
		color: #fff;
		font-size: 13px;
		font-weight: 700;
	}
	.selected .check {
		background: var(--accent);
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-3);
		min-width: 0;
	}
	.titlerow {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		min-width: 0;
	}
	.title-main {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 4px;
	}
	.title {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.title-after {
		flex: none;
		display: inline-flex;
		align-items: center;
		color: var(--accent);
	}
	.menu {
		flex-shrink: 0;
		margin: -4px -6px -4px 0;
	}
	.menu :global(button:focus-visible) {
		outline-offset: -2px;
	}
	.desc {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.badges {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
	}
	.badges:empty {
		display: none;
	}
	.meta {
		color: var(--text-faint);
		font-size: var(--text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.footer {
		margin-top: auto;
		cursor: default;
	}
	.footer > :global(button) {
		display: block;
		width: 100%;
		text-align: left;
		font: inherit;
	}
	.footer > :global(button:focus-visible) {
		outline-offset: -2px;
	}
</style>
