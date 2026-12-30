<script lang="ts">
	import { untrack } from "svelte";
	import { useApp } from "$/app/state.svelte";
	import type { ArtOf } from "$/app/music.svelte";
	import Icon from "./Icon.svelte";

	/** The picture of an album. It is asked for once it comes into sight, because a library has thousands. */
	let { of, large = false }: { of: ArtOf | null; large?: boolean } = $props();
	const { music, pictures } = useApp();
	let seen = $state(false);
	let url = $state<string | null>(null);
	const look = $derived(of?.look);
	const key = $derived(of && `${of.kind === "youtube" ? of.videoId : of.trackId}:${look?.blobSha256}`);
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
		const now = untrack(() => of);
		if (!seen || !now) return;
		let live = true;
		const show = (found: string | null) => live && (url = found);
		const chosen = now.look?.blobSha256;
		const lease = chosen ? pictures.acquire(chosen, {}, { thumbnail: !large }) : null;
		// A picture that was deleted since gives way to the one of the file.
		if (lease) void lease.url.then(found => (found ? show(found) : live && music.art(now, large).then(show)));
		else void music.art(now, large).then(show);
		return () => {
			live = false;
			lease?.release();
		};
	});
	/** Not every video has a large picture. In its place comes a tiny gray one, or nothing. */
	const LARGE = "maxresdefault";
	const instead = () => (url = url?.includes(LARGE) ? url.replace(LARGE, "mqdefault") : null);
</script>

<span class="art" class:large aria-hidden="true" {@attach watch}>
	{#if url}<img src={url} alt="" referrerpolicy="no-referrer" draggable="false" style:object-position={look && `${look.x}% ${look.y}%`} style:transform-origin={look && `${look.x}% ${look.y}%`} style:scale={look && look.zoom / 100} onload={e => url?.includes(LARGE) && (e.currentTarget as HTMLImageElement).naturalWidth <= 120 && instead()} onerror={instead} />{:else}<Icon name={of?.kind === "youtube" ? "youtube" : "music"} small={!large} />{/if}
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
		/* A veil, so that a row darkens under it too. */
		background-color: var(--color-hover);
		color: var(--color-text-faint);
	}
	.large {
		width: 100%;
		height: auto;
		aspect-ratio: 1;
		border-radius: 0;
	}
	img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
