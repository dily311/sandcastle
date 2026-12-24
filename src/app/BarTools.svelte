<script lang="ts">
	import type { Snippet } from "svelte";
	import { putInBar } from "./bar.svelte";

	/** Draws these buttons at the right of the bar over the page. */
	let { children }: { children: Snippet } = $props();
	$effect(() => putInBar(children));
</script>
