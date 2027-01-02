<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "./state.svelte";
	import { statusForPlace } from "./statusDisplays";
	import Status from "./side/Status.svelte";
	let { story, legacyAllowed = true }: { story: Story; legacyAllowed?: boolean } = $props();
	const app = useApp();
	const layout = $derived(statusForPlace(app, story, "inline"));
</script>
{#if layout.entries.length}<Status {story} inline currentOnly displays={layout.entries} />
{:else if layout.legacy && legacyAllowed}<Status {story} inline />{/if}
