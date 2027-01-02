<script lang="ts">
	import { dressed } from "$/app/appearance.svelte";
	import { t } from "$/i18n/index.svelte";
	import { ensureThemeLoaded } from "$/lib/design/themes/load";

	/** A small app wearing the theme: the sidebar, a talk, and the field to write in. */
	let { theme, mode, bubbles }: { theme: string; mode: "light" | "dark"; bubbles: boolean } = $props();
	$effect(() => void ensureThemeLoaded(theme).catch(() => {}));
</script>

<div class="app" class:bubbles data-theme={dressed(theme, mode)} aria-hidden="true">
	<div class="side">
		<b>Sandcastle</b>
		<span class="on">{t("nav.stories")}</span>
		<span>{t("nav.characters")}</span>
		<span>{t("nav.settings")}</span>
	</div>
	<div class="main">
		<div class="bar"><b>{t("theme.sampleStory")}</b></div>
		<div class="talk">
			<small>{t("theme.sampleTime")}</small>
			<div class="line"><i></i><div><b>{t("theme.samplePerson")}</b><p>{t("theme.sampleOther")}</p></div></div>
			<div class="line mine"><div><p>{t("theme.sampleMine")}</p></div></div>
		</div>
		<div class="write"><span>{t("common.search")}</span><em>{t("common.save")}</em></div>
	</div>
</div>

<style>
	.app {
		display: flex;
		height: 14rem;
		overflow: hidden;
		border-radius: var(--radius-card);
		box-shadow: 0 0 0 var(--stroke-thin) var(--color-selected);
		background: var(--color-canvas);
		color: var(--color-text);
		font: var(--text-caption);
	}
	.side {
		display: flex;
		flex: 0 0 24%;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-12) var(--space-8);
		background: var(--color-panel);
	}
	.side b {
		padding: 0 var(--space-8) var(--space-8);
	}
	.side span {
		padding: var(--space-4) var(--space-8);
		border-radius: var(--radius-small);
		color: var(--color-text-soft);
	}
	.side .on {
		background: var(--color-selected);
		color: var(--color-on-selected);
	}
	.main {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		background: var(--color-chat);
	}
	.bar {
		padding: var(--space-8) var(--space-12);
		background: var(--color-main);
	}
	.talk {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-8);
		min-height: 0;
		padding: var(--space-8) var(--space-12);
		overflow: hidden;
	}
	small {
		align-self: center;
		padding: var(--space-2) var(--space-8);
		border-radius: var(--radius-small);
		background: var(--color-sunken);
		color: var(--color-text-soft);
	}
	.line {
		display: flex;
		gap: var(--space-8);
	}
	i {
		flex-shrink: 0;
		width: 1.5rem;
		height: var(--height-control-small);
		border-radius: var(--radius-round);
		background: var(--color-pink-soft);
	}
	p {
		font: var(--text-body);
	}
	.mine p {
		width: fit-content;
		padding: var(--space-4) var(--space-8);
		border-radius: var(--radius-control);
		background: var(--color-accent-soft);
	}
	.bubbles p {
		width: fit-content;
		padding: var(--space-4) var(--space-8);
		border-radius: var(--radius-control);
		background: var(--color-main);
	}
	.bubbles .mine {
		justify-content: flex-end;
	}
	.bubbles .mine p {
		background: var(--color-accent);
		color: var(--color-on-accent);
	}
	.write {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 0 var(--space-12) var(--space-12);
		padding: var(--space-4) var(--space-4) var(--space-4) var(--space-12);
		border-radius: var(--radius-control);
		background: var(--color-sunken);
		color: var(--color-text-soft);
	}
	em {
		padding: var(--space-4) var(--space-12);
		border-radius: var(--radius-small);
		background: var(--color-accent);
		color: var(--color-on-accent);
		font-style: normal;
		font-weight: var(--weight-strong);
	}
</style>
