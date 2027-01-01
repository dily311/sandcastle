<script lang="ts">
	import Fold from "./Fold.svelte";
	import { tick } from "svelte";
	import { DEFAULT_MUSIC } from "$/app/music";
	import Select from "$/ui/Select.svelte";
	import { MEMORY } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import LinkRow from "./LinkRow.svelte";
	import MediaRows from "./MediaRows.svelte";
	import MemoryGroup from "./MemoryGroup.svelte";
	import PromptGroup from "./PromptGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	/** `item` names the part that was asked for. */
	let { item }: { item?: string } = $props();
	const app = useApp();
	const music = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	const setMusic = (patch: Partial<typeof music>) => app.change({ music: { ...music, ...patch } });
	const parts = $state<Record<string, HTMLElement>>({});
	$effect(() => {
		// The page goes to its top first.
		const part = item && parts[item];
		if (part) void tick().then(() => part.firstElementChild?.scrollIntoView?.({ block: "start" }));
	});
	/** The instructions of a feature stand with it, and only while it is used. */
	const writing = ["ghostwrite", "continueReply", "regenerateReply", "variables", "aside", "agent"] as const;
	const narrators = ["author", "speakers", "narratorOmniscient", "narratorLimited", "narratorObserver", "narratorFirstPerson"] as const;
</script>

<Section title={t("settings.chat")}>
	{#if app.settings}
		<div class="part" bind:this={parts[MEMORY]}><MemoryGroup /></div>
		<Group title={t("settings.convenience")}>
			<LinkRow tab="status" />
			<LinkRow tab="quick" />
			<LinkRow tab="regex" />
		</Group>
		<Group title={t("settings.play")}>
			<Row label={t("settings.storyCards")} help={t("settings.storyCardsHelp")}><div class="both"><Button aria-label={t("settings.manageOf", { name: t("settings.cards") })} onclick={() => app.router.go({ page: "settings", tab: "cards" })}>{t("side.manage")}</Button><Switch label={t("settings.storyCards")} checked={app.settings.storyCards} onchange={storyCards => app.change({ storyCards })} /></div></Row>
			<Row label={t("settings.game")} help={t("settings.gameHelp")}><Switch label={t("settings.game")} checked={app.settings.gameEnabled} onchange={gameEnabled => app.change({ gameEnabled })} /></Row>
		</Group>
	<Group title={t("settings.music.story")}>
		<Row label={t("settings.music.autoplay")} help={t("settings.music.autoplayHelp")}><Switch label={t("settings.music.autoplay")} checked={music.autoplayInStory} onchange={autoplayInStory => setMusic({ autoplayInStory })} /></Row>
		<Row field label={t("settings.music.leave")}>
			<Select
				label={t("settings.music.leave")}
				value={music.onLeaveStory}
				options={[
					{ value: "pause", label: t("settings.music.leave.pause") },
					{ value: "keep", label: t("settings.music.leave.keep") },
				]}
				onchange={onLeaveStory => setMusic({ onLeaveStory })}
			/>
		</Row>
	</Group>
		<Group title={t("settings.media")}><MediaRows kind="translation" /></Group>
		<Group><MediaRows kind="speech" /></Group>
		<Group><MediaRows kind="image" /></Group>
		<Group>
			<Fold title={t("settings.advanced")}>
				<PromptGroup label={t("prompts.writing")} names={writing} />
				<PromptGroup label={t("prompts.narrators")} names={narrators} />
				{#if app.settings.storyCards}<PromptGroup label={t("prompts.of.cards")} names={["cards"]} />{/if}
				{#if app.settings.gameEnabled}<PromptGroup label={t("prompts.of.game")} names={["gameScene", "stageDirection"]} />{/if}
				<PromptGroup label={t("prompts.of.bgm")} names={["bgm"]} />
			</Fold>
		</Group>
	{/if}
</Section>

<style>
	.both {
		display: flex;
		align-items: center;
		gap: var(--space-12);
	}
	.part {
		display: contents;
	}
	/* The title of the page lies over the top. */
	.part > :global(h3) {
		scroll-margin-top: var(--space-64);
	}
</style>
