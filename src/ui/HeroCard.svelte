<script lang="ts">
	import type { Snippet } from "svelte";
	import { seed } from "./seed";

	/** One thing shown large, with words over its picture. Without a picture its first letter stands there. */
	let { label, title, quote, url, details, action, corner }: { label: string; title: string; quote?: string; url: string | null; details?: Snippet; action: Snippet; corner?: Snippet } = $props();
	const letter = $derived(/[\p{L}\p{N}]/u.exec(title)?.[0] ?? "");
</script>

<section aria-label={label} class:pictured={url} data-letter="" style:--hue={seed(title.trim()) % 360}>
	{#if url}<img src={url} alt="" draggable="false" /><i class="shade" aria-hidden="true"></i>{:else}<span class="letter" data-letter={letter} aria-hidden="true"></span>{/if}
	<div class="words">
		<h1>{title}</h1>
		{#if quote}<p class="quote">{quote}</p>{/if}
		{#if details}<p class="details">{@render details()}</p>{/if}
		{@render action()}
	</div>
	{#if corner}<div class="corner">{@render corner()}</div>{/if}
</section>

<style>
	section {
		position: relative;
		display: flex;
		align-items: flex-end;
		height: 100%;
		min-height: 23.25rem;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--letter-bg);
		color: var(--letter-ink);
		container-type: inline-size;
	}
	.pictured {
		color: var(--on-photo);
	}
	img,
	.shade {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: 50% 30%;
	}
	.shade {
		background: var(--on-photo-shade);
	}
	.letter {
		position: absolute;
		top: 50%;
		right: 14cqw;
		font-family: var(--font-story);
		font-size: 9rem;
		line-height: 1;
		opacity: 0.35;
		translate: 0 -50%;
	}
	.letter::before {
		content: attr(data-letter);
	}
	.words {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		width: 100%;
		padding: var(--space-4) var(--content-inset);
	}
	h1 {
		max-width: 26ch;
		font-family: var(--font-heading, var(--font-story));
		font-size: var(--fs-hero);
		font-weight: var(--fw-bold);
		letter-spacing: -0.02em;
		line-height: 1.35;
	}
	.quote {
		display: -webkit-box;
		max-width: 42ch;
		margin-top: var(--space-15);
		overflow: hidden;
		-webkit-box-orient: vertical;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		font-family: var(--font-story);
		font-size: var(--fs-row);
		line-height: 1.6;
	}
	.details {
		display: flex;
		flex-wrap: wrap;
		gap: 0 var(--space-3);
		margin: var(--space-2) 0 var(--space-4);
		font-size: var(--fs-secondary);
	}
	.details > :global(:not(:first-child)) {
		opacity: 0.85;
	}
	.corner {
		position: absolute;
		top: var(--space-35);
		right: var(--space-35);
	}
	@media (max-width: 900px) {
		section {
			min-height: 24rem;
		}
		.letter {
			top: 32%;
		}
	}
</style>
