<script lang="ts" module>
	import type { IconName } from "$/ui/icons";

	export interface Tile {
		label: string;
		icon: IconName;
		tone: "red" | "pink" | "orange" | "yellow" | "green" | "sky" | "blue" | "purple" | "gray";
		on?: boolean;
		disabled?: boolean;
		run: () => void;
	}
</script>

<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";

	/** What can be sent besides words, in the place of the keyboard. */
	let { tiles }: { tiles: Tile[] } = $props();
</script>

<div class="tray" role="group" aria-label={t("tray.title")}>
	{#each tiles as tile (tile.label)}
		<button type="button" class={tile.tone} aria-pressed={tile.on} disabled={tile.disabled} onclick={tile.run}><i><Icon name={tile.icon} /></i>{tile.label}</button>
	{/each}
</div>

<style>
	.tray {
		display: grid;
		flex-shrink: 0;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: var(--space-16) var(--space-4);
		max-height: 45%;
		padding: var(--space-12) 0;
		overflow-y: auto;
	}
	button {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-6);
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font: var(--text-caption);
		text-align: center;
	}
	i {
		display: grid;
		place-items: center;
		width: var(--height-item);
		height: var(--height-item);
		border-radius: var(--radius-app);
		background-color: var(--tone);
		color: var(--ink);
	}
	button:hover:enabled i {
		translate: 0 calc(-1 * var(--space-2));
	}
	button:disabled {
		opacity: var(--opacity-disabled);
	}
	[aria-pressed="true"] {
		font-weight: var(--weight-strong);
	}
	[aria-pressed="true"] i {
		outline: var(--stroke-thick) solid var(--color-text);
		outline-offset: var(--stroke-thick);
	}
	.red {
		--tone: var(--color-red-soft);
		--ink: var(--color-red-text);
	}
	.pink {
		--tone: var(--color-pink-soft);
		--ink: var(--color-pink-text);
	}
	.orange {
		--tone: var(--color-orange-soft);
		--ink: var(--color-orange-text);
	}
	.yellow {
		--tone: var(--color-yellow-soft);
		--ink: var(--color-yellow-text);
	}
	.green {
		--tone: var(--color-green-soft);
		--ink: var(--color-green-text);
	}
	.sky {
		--tone: var(--color-sky-soft);
		--ink: var(--color-sky-text);
	}
	.blue {
		--tone: var(--color-blue-soft);
		--ink: var(--color-blue-text);
	}
	.purple {
		--tone: var(--color-purple-soft);
		--ink: var(--color-purple-text);
	}
	.gray {
		--tone: var(--color-sunken);
		--ink: var(--color-text-soft);
	}
</style>
