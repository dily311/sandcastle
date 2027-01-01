<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Popover from "$/ui/Popover.svelte";
	import Status from "./side/Status.svelte";

	/** The status panels of a story, one press away while it is read. */
	let { story }: { story: Story } = $props();
</script>

<Popover icon="status" label={t("status.show")} role="dialog" changes>
	<div><Status {story} currentOnly /></div>
</Popover>

<style>
	div {
		width: min(var(--width-popover), calc(100vw - var(--space-32)));
	}
</style>
