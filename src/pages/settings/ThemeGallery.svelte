<script lang="ts">
	import { type Dress, dressed, shownMode, themes } from "$/app/appearance.svelte";
	import { t } from "$/i18n/index.svelte";
	import Menu, { type MenuItem } from "$/ui/Menu.svelte";

	/** `app` is the theme that a story without its own wears, as the first choice. */
	let { value, app, menu, onchange }: { value: string; app?: string; menu?: (theme: Dress) => MenuItem[]; onchange: (theme: string) => void } = $props();
	const name = $props.id();
	const all = $derived([...(app ? [{ id: "", wears: app, name: t("look.appTheme") }] : []), ...themes().map(x => ({ ...x, wears: x.id }))]);
</script>

<div class="gallery" role="radiogroup" aria-label={t("settings.theme")}>
	{#each all as theme (theme.id)}
		<!-- The card wears the theme, so its colors are the real tokens. -->
		<div class="card" data-theme={dressed(theme.wears, shownMode())} data-region="main" class:on={theme.id === value}>
		<label>
			<input class="sr-only" type="radio" {name} checked={theme.id === value} onchange={() => onchange(theme.id)} />
			<span class="stripes" aria-hidden="true"><i></i><i></i><i></i></span>
			<span class="foot"><span class="dot"></span><b>{theme.name}</b><span class="accent"></span></span>
		</label>
		{#if menu}<div class="menu"><Menu label={t("stories.menu", { title: theme.name })} items={menu(theme)} /></div>{/if}
		</div>
	{/each}
</div>

<style>
	.gallery {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(11.875rem, 45%), 1fr));
		gap: var(--space-12);
		padding: var(--space-12) 0;
	}
	.card {
		position: relative;
		border-radius: var(--radius-control);
		box-shadow: 0 0 0 var(--stroke-thin) var(--color-selected);
		color: var(--color-text);
	}
	label {
		display: flex;
		flex-direction: column;
		overflow: hidden;
		border-radius: inherit;
		cursor: pointer;
	}
	.menu {
		position: absolute;
		top: var(--space-4);
		right: var(--space-4);
	}
	.menu :global(button[aria-haspopup]) {
		background: var(--color-main);
	}
	.card:hover {
		box-shadow: 0 0 0 var(--stroke-thin) var(--color-text-soft);
	}
	.card.on {
		box-shadow: 0 0 0 var(--stroke-thick) var(--color-text);
	}
	.card:has(input:focus-visible) {
		outline: var(--stroke-thick) solid var(--color-focus);
		outline-offset: 3px;
	}
	.stripes {
		display: flex;
		flex-direction: column;
		height: 4rem;
	}
	i {
		flex: 1;
		background: var(--color-canvas);
	}
	i:nth-child(2) {
		background: var(--color-panel);
	}
	i:nth-child(3) {
		background: var(--color-accent-soft);
	}
	.foot {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		height: 2.875rem;
		padding: 0 var(--space-12);
		background: var(--color-main);
	}
	.dot {
		width: 0.8125rem;
		height: 0.8125rem;
		flex-shrink: 0;
		border: var(--stroke-thick) solid var(--color-text);
		border-radius: var(--radius-round);
	}
	.on .dot {
		background: var(--color-accent);
	}
	b {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body-strong);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.accent {
		width: 0.875rem;
		height: 0.875rem;
		flex-shrink: 0;
		border-radius: var(--radius-small);
		background: var(--color-accent);
	}
</style>
