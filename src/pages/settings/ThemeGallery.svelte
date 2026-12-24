<script lang="ts">
	import { type Dress, shownMode, themes } from "$/app/appearance.svelte";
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
		<div class="card" data-theme={theme.wears} data-mode={shownMode()} class:on={theme.id === value}>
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
		gap: var(--space-3);
		padding: var(--space-3) 0;
	}
	.card {
		position: relative;
		border-radius: var(--radius-sm);
		box-shadow: 0 0 0 1px var(--bg-active);
		color: var(--text-primary);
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
		top: 0.25rem;
		right: 0.25rem;
	}
	.menu :global(button[aria-haspopup]) {
		background: var(--bg-main);
	}
	.card:hover {
		box-shadow: 0 0 0 1px var(--text-secondary);
	}
	.card.on {
		box-shadow: 0 0 0 2px var(--text-secondary);
	}
	.card:has(input:focus-visible) {
		outline: 2px solid var(--focus-ring);
		outline-offset: 0.1875rem;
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
		background: var(--text-primary);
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
