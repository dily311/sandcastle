<script lang="ts">
	import { t } from "$/i18n/index.svelte";

	/** A small app wearing the theme: the sidebar, a talk, and the field to write in. */
	let { theme, mode, bubbles }: { theme: string; mode: "light" | "dark"; bubbles: boolean } = $props();
</script>

<div class="app" class:bubbles data-theme={theme} data-mode={mode} aria-hidden="true">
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
		border-radius: var(--radius-md);
		box-shadow: 0 0 0 1px var(--bg-active);
		background: var(--bg-app);
		color: var(--text-primary);
		font-size: var(--fs-caption);
	}
	.side {
		display: flex;
		flex: 0 0 24%;
		flex-direction: column;
		gap: 0.125rem;
		padding: var(--space-3) var(--space-2);
		background: var(--bg-sidebar);
	}
	.side b {
		padding: 0 var(--space-2) var(--space-2);
	}
	.side span {
		padding: 0.25rem var(--space-2);
		border-radius: 0.375rem;
		color: var(--text-secondary);
	}
	.side .on {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.main {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		background: var(--bg-chat);
	}
	.bar {
		padding: var(--space-2) var(--space-3);
		background: var(--bg-main);
	}
	.talk {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-2);
		min-height: 0;
		padding: var(--space-2) var(--space-3);
		overflow: hidden;
	}
	small {
		align-self: center;
		padding: 0.125rem var(--space-2);
		border-radius: 0.375rem;
		background: var(--bg-sunken);
		color: var(--text-secondary);
	}
	.line {
		display: flex;
		gap: var(--space-2);
	}
	i {
		flex-shrink: 0;
		width: 1.5rem;
		height: 1.5rem;
		border-radius: var(--radius-round);
		background: var(--pink-soft);
	}
	p {
		font-size: var(--fs-secondary);
	}
	.mine p {
		width: fit-content;
		padding: 0.25rem var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--accent-soft);
	}
	.bubbles p {
		width: fit-content;
		padding: 0.25rem var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	.bubbles .mine {
		justify-content: flex-end;
	}
	.bubbles .mine p {
		background: var(--accent);
		color: var(--accent-contrast);
	}
	.write {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 0 var(--space-3) var(--space-3);
		padding: 0.25rem 0.25rem 0.25rem var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
	}
	em {
		padding: 0.25rem var(--space-3);
		border-radius: 0.375rem;
		background: var(--accent);
		color: var(--accent-contrast);
		font-style: normal;
		font-weight: var(--fw-bold);
	}
</style>
