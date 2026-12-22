<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const FEWEST = 5;
	const MOST = 10;
	const recent = $derived(app.settings?.chapterRecent ?? 8);
</script>

<Section title={t("settings.context")} lead={t("settings.contextLead")}>
	{#if app.settings}
		<Group>
			<Row label={t("chapters.recent")} help={t("chapters.recentHelp", { count: String(recent) })}>
				<div role="group" aria-label={t("chapters.recent")}>
					<IconButton icon="down" label={t("chapters.fewer")} disabled={recent <= FEWEST} onclick={() => app.change({ chapterRecent: recent - 1 })} />
					<output>{recent}</output>
					<IconButton icon="up" label={t("chapters.more")} disabled={recent >= MOST} onclick={() => app.change({ chapterRecent: recent + 1 })} />
				</div>
			</Row>
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></Row>
		</Group>
	{/if}
</Section>

<style>
	div {
		display: inline-flex;
		align-items: center;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	output {
		min-width: 1.5rem;
		font-variant-numeric: tabular-nums;
		text-align: center;
	}
	div :global(button:disabled) {
		opacity: 0.3;
	}
</style>
