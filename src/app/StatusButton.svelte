<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Popover from "$/ui/Popover.svelte";
	import Status from "./side/Status.svelte";
	import StatusGlyph from "./StatusGlyph.svelte";
	import type { ResolvedStatusDisplay } from "./statusDisplays";
	let { story, display }: { story: Story; display?: ResolvedStatusDisplay } = $props();
</script>
{#if display}
	<div class="trigger"><Popover label={t("statusConfig.showOf", { name: display.name })} role="dialog" changes fit end>
		{#snippet button()}<StatusGlyph display={display!} />{/snippet}
		<div class="contents"><Status {story} currentOnly displays={[display]} /></div>
	</Popover></div>
{:else}
	<Popover icon="status" label={t("status.show")} role="dialog" changes>
		<div class="contents"><Status {story} currentOnly /></div>
	</Popover>
{/if}
<style>
	.contents { width: min(var(--width-popover), calc(100vw - var(--space-32))); }
	.trigger { flex-shrink: 0; }
	.trigger > :global(button.wide) { min-height: var(--height-control); width: var(--height-control); padding: 0; justify-content: center; }
</style>
