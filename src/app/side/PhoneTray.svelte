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
		gap: var(--space-4) var(--space-1);
		max-height: 45%;
		padding: var(--space-3) 0;
		overflow-y: auto;
	}
	button {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.375rem;
		min-width: 0;
		padding: 0;
		border: 0;
		background: none;
		font-size: var(--fs-caption);
		line-height: 1.3;
		text-align: center;
	}
	i {
		display: grid;
		place-items: center;
		width: 3.25rem;
		height: 3.25rem;
		border-radius: var(--radius-md);
		background: var(--tone);
		color: var(--bg-main);
	}
	button:hover:enabled i {
		filter: brightness(1.05);
	}
	button:disabled {
		opacity: var(--disabled-opacity);
	}
	[aria-pressed="true"] {
		font-weight: var(--fw-bold);
	}
	[aria-pressed="true"] i {
		outline: 2px solid var(--text-primary);
		outline-offset: 2px;
	}
	.red {
		--tone: var(--red);
	}
	.pink {
		--tone: var(--pink);
	}
	.orange {
		--tone: var(--orange);
	}
	.yellow {
		--tone: var(--yellow);
	}
	.green {
		--tone: var(--green);
	}
	.sky {
		--tone: var(--sky);
	}
	.blue {
		--tone: var(--blue);
	}
	.purple {
		--tone: var(--purple);
	}
	.gray {
		--tone: var(--text-secondary);
	}
</style>
