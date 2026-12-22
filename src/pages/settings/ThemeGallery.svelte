<script lang="ts">
	import { shownMode, themes } from "$/app/appearance.svelte";
	import { t } from "$/i18n/index.svelte";

	let { value, onchange }: { value: string; onchange: (theme: string) => void } = $props();
	const name = $props.id();
</script>

<div class="gallery" role="radiogroup" aria-label={t("settings.theme")}>
	{#each themes() as theme (theme.id)}
		<!-- The card wears the theme, so its colors are the real tokens. -->
		<label data-theme={theme.id} data-mode={shownMode()} class:on={theme.id === value}>
			<input class="sr-only" type="radio" {name} checked={theme.id === value} onchange={() => onchange(theme.id)} />
			<span class="stripes" aria-hidden="true"><i></i><i></i><i></i></span>
			<span class="foot"><span class="dot"></span><b>{theme.name}</b><span class="accent"></span></span>
		</label>
	{/each}
</div>

<style>
	.gallery {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(11.875rem, 45%), 1fr));
		gap: var(--space-3);
		padding: var(--space-3) 0;
	}
	label {
		position: relative;
		display: flex;
		flex-direction: column;
		overflow: hidden;
		border-radius: var(--radius-sm);
		box-shadow: 0 0 0 1px var(--bg-active);
		color: var(--text-primary);
		cursor: pointer;
	}
	label:hover {
		box-shadow: 0 0 0 1px var(--text-secondary);
	}
	label.on {
		box-shadow: 0 0 0 2px var(--accent);
	}
	label:has(:focus-visible) {
		outline: 2px solid var(--focus-ring);
		outline-offset: 3px;
	}
	.stripes {
		display: flex;
		flex-direction: column;
		height: 4rem;
	}
	i {
		flex: 1;
		background: var(--bg-app);
	}
	i:nth-child(2) {
		background: var(--bg-sidebar);
	}
	i:nth-child(3) {
		background: var(--accent-soft);
	}
	.foot {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: 2.875rem;
		padding: 0 var(--space-3);
		background: var(--bg-main);
	}
	.dot {
		width: 0.8125rem;
		height: 0.8125rem;
		flex-shrink: 0;
		border: 2px solid var(--text-primary);
		border-radius: var(--radius-round);
	}
	.on .dot {
		background: var(--accent);
	}
	b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font-size: var(--fs-secondary);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.accent {
		width: 0.875rem;
		height: 0.875rem;
		flex-shrink: 0;
		border-radius: 0.25rem;
		background: var(--accent);
	}
</style>
