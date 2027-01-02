<script lang="ts">
	import Icon from "$/ui/Icon.svelte";
	import Picture from "$/ui/Picture.svelte";
	import type { StatusDisplay } from "./statusDisplays";
	let { display }: { display: StatusDisplay } = $props();
	let failed = $state<string | null>(null);
</script>
<span class="glyph" aria-hidden="true">
	{#if display.blobSha256 && display.blobSha256 !== failed}
		{#key display.blobSha256}<Picture lazy={false} sha256={display.blobSha256} thumbnail onstatus={state => { if (state === "missing") failed = display.blobSha256 ?? null; }} />{/key}
	{:else if display.emoji}<span>{display.emoji}</span>
	{:else}<Icon name="status" small />{/if}
</span>
<style>
	.glyph { display: inline-grid; flex-shrink: 0; place-items: center; width: var(--height-control-small); height: var(--height-control-small); overflow: hidden; font: var(--text-section); }
	.glyph :global(img) { width: 100%; height: 100%; object-fit: contain; }
</style>
