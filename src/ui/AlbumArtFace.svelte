<script lang="ts">
	import type { Attachment } from "svelte/attachments";
	import type { MusicArtV1 as Look } from "$/lib/bindings";
	import Icon from "./Icon.svelte";
	let { url, large = false, look, youtube = false, watch, onload, onerror }: {
		url: string | null; large?: boolean; look?: Look | null; youtube?: boolean;
		watch?: Attachment<HTMLElement>; onload?: (e: Event) => void; onerror?: () => void;
	} = $props();
</script>

<span class="art" class:large aria-hidden="true" {@attach watch}>
	{#if url}<img src={url} alt="" referrerpolicy="no-referrer" draggable="false" style:object-position={look && `${look.x}% ${look.y}%`} style:transform-origin={look && `${look.x}% ${look.y}%`} style:scale={look && look.zoom / 100} {onload} {onerror} />{:else}<Icon name={youtube ? "youtube" : "music"} small={!large} />{/if}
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
