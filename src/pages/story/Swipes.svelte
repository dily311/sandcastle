<script lang="ts">
	import type { EventRecordV1_Serialize as StoryEvent } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";

	/** Steps through the tries at one reply. Not shown while there is only one. */
	let { storyId, event, onselect }: { storyId: string; event: StoryEvent; onselect: (index: number) => void } = $props();
	const app = useApp();
	let count = $state(0);
	let at = $state(0);
	$effect(() => {
		app.commands.storyListSwipesV1(storyId, event.seq).then(
			tries => {
				count = tries.length;
				at = Math.max(0, tries.findIndex(one => one.isActive));
			},
			() => {}, // The reply itself is still there to read.
		);
	});
</script>

{#if count > 1}
	<div role="group" aria-label={t("swipe.label")}>
		<IconButton icon="back" label={t("swipe.before")} disabled={at === 0} onclick={() => onselect(at - 1)} />
		<span>{at + 1} / {count}</span>
		<IconButton icon="forward" label={t("swipe.after")} disabled={at === count - 1} onclick={() => onselect(at + 1)} />
	</div>
{/if}

<style>
	div {
		display: flex;
		align-items: center;
		align-self: flex-end;
		gap: var(--space-4);
		margin-top: calc(-1 * var(--space-12));
		color: var(--color-text-soft);
		font: var(--text-caption);
		font-variant-numeric: tabular-nums;
	}
	div > :global(button) {
		width: 2rem;
		height: var(--height-control);
	}
</style>
