<script lang="ts">
	import type { FaceShapeV1, PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Portrait from "./Portrait.svelte";

	let { person, size = "1.875rem", shape = "rounded" }: { person: Person; size?: string; shape?: Exclude<FaceShapeV1, "none"> } = $props();
</script>

<span class={shape} data-part="face" style:width={size} style:height={shape === "portrait" ? `calc(${size} * 4 / 3)` : size} style:font-size="calc({size} * 0.45)"><Portrait {person} /></span>

<style>
	span {
		display: inline-flex;
		flex-shrink: 0;
		overflow: hidden;
		border-radius: var(--radius-control);
	}
	.circle {
		border-radius: var(--radius-round);
	}
</style>
