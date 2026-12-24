<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Portrait from "./Portrait.svelte";

	let { person, size = "1.875rem" }: { person: Person; size?: string } = $props();
</script>

<span style:width={size} style:height={size} style:font-size="calc({size} * 0.45)"><Portrait {person} /></span>

<style>
	span {
		display: inline-flex;
		flex-shrink: 0;
		overflow: hidden;
		border-radius: var(--radius-round);
		font-family: var(--font-ui);
	}
</style>
