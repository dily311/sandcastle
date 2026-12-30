<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import type { ArtOf } from "$/app/music.svelte";
	import Icon from "./Icon.svelte";

	/** The picture of an album. It is asked for once it comes into sight, because a library has thousands. */
	let { of, large = false }: { of: ArtOf | null; large?: boolean } = $props();
	const { music } = useApp();
	let seen = $state(false);
	let url = $state<string | null>(null);
	const key = $derived(of && (of.kind === "youtube" ? of.videoId : of.trackId));
	function watch(element: HTMLElement) {
		if (typeof IntersectionObserver === "undefined") return void (seen = true);
		const observer = new IntersectionObserver(entries => {
			if (!entries.some(e => e.isIntersecting)) return;
			seen = true;
			observer.disconnect();
		});
		observer.observe(element);
		return () => observer.disconnect();
	}
	$effect(() => {
		void key;
		url = null;
		if (!seen || !of) return;
		let live = true;
		void music.art(of).then(found => live && (url = found));
		return () => (live = false);
	});
</script>

<span class="art" class:large aria-hidden="true" {@attach watch}>
	{#if url}<img src={url} alt="" referrerpolicy="no-referrer" onerror={() => (url = null)} />{:else}<Icon name={of?.kind === "youtube" ? "youtube" : "music"} small={!large} />{/if}
</span>

<style>
	.art {
		display: grid;
		flex: none;
		place-items: center;
		width: var(--size-avatar-item);
		height: var(--size-avatar-item);
		overflow: hidden;
		border-radius: var(--radius-small);
		background-color: var(--color-input);
		color: var(--color-text-faint);
	}
	.large {
		width: var(--width-cell);
		height: var(--width-cell);
		border-radius: var(--radius-control);
	}
	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
