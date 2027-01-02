<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Popover from "$/ui/Popover.svelte";
	import type { QuickButton } from "./commands";

	/** Prepared words and commands, one press from the field. */
	let { buttons, disabled, onpress }: { buttons: QuickButton[]; disabled: boolean; onpress: (button: QuickButton) => void } = $props();
</script>

<Popover icon="bolt" label={t("quick.bar")} role="menu" above>
	{#snippet children(close)}
		<div>
			{#each buttons as button, i (i)}<button type="button" class="sc-press sc-press-inset" role="menuitem" {disabled} onclick={() => (close(), onpress(button))}><b>{button.label}</b><small>{button.message}</small></button>{/each}
		</div>
	{/snippet}
</Popover>

<style>
	div {
		width: min(var(--width-options), calc(100vw - var(--space-32)));
	}
	button {
		display: flex;
		flex-direction: column;
		justify-content: center;
		width: 100%;
		min-height: var(--height-item);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		text-align: left;
	}
	button > * {
		max-width: 100%;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	b {
		font: var(--text-body-medium);
	}
	small {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
</style>
