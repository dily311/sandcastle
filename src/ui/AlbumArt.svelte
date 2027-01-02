<script lang="ts">
	import { untrack } from "svelte";
	import { useApp } from "$/app/state.svelte";
	import type { ArtOf } from "$/app/music.svelte";
	import AlbumArtFace from "./AlbumArtFace.svelte";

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

<AlbumArtFace {url} {large} {look} youtube={of?.kind === "youtube"} {watch} onload={e => url?.includes(LARGE) && (e.currentTarget as HTMLImageElement).naturalWidth <= 120 && instead()} onerror={instead} />