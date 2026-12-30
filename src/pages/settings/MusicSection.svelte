<script lang="ts">
	import { DEFAULT_MUSIC } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Range from "$/ui/Range.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Group from "./Group.svelte";
	import MusicFolders from "./MusicFolders.svelte";
	import PromptGroup from "./PromptGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const music = $derived(app.settings?.music ?? DEFAULT_MUSIC);
	const browser = app.transport.remoteInfo?.mode === "browser";
	const set = (patch: Partial<typeof music>) => app.change({ music: { ...music, ...patch } });
	let moving = $state<{ volume?: number; fadeMs?: number; duckPercent?: number }>({});
</script>

{#snippet slide(key: "volume" | "fadeMs" | "duckPercent", label: string, max: number, step: number, shown: (value: number) => string)}
	<div class="slide">
		<Range {label} value={music[key]} {max} {step} oninput={value => (moving = { ...moving, [key]: value })} onchange={value => ((moving = {}), set({ [key]: value } as Partial<typeof music>))} />
		<output>{shown(moving[key] ?? music[key])}</output>
	</div>
{/snippet}

<Section title={t("settings.music")}>
	{#if app.settings}
	{#if !browser}<Group><MusicFolders /></Group>{/if}
	<Group title={t("settings.music.player")}>
		<Row label={t("settings.music.always")} help={t("settings.music.alwaysHelp")}><Switch label={t("settings.music.always")} checked={music.alwaysShown} onchange={alwaysShown => set({ alwaysShown })} /></Row>
		<Row field label={t("settings.music.volume")}>{@render slide("volume", t("settings.music.volume"), 100, 1, n => `${n}%`)}</Row>
		<Row field label={t("settings.music.fade")}>{@render slide("fadeMs", t("settings.music.fade"), 3000, 100, n => t("settings.music.seconds", { n: (n / 1000).toFixed(1) }))}</Row>
		<Row field label={t("settings.music.duck")}>{@render slide("duckPercent", t("settings.music.duck"), 100, 5, n => `${n}%`)}</Row>
		{#if browser}
			<Row label={t("settings.music.youtube")} help={t("settings.music.youtubeBrowser")}><Switch label={t("settings.music.youtube")} checked={false} disabled onchange={() => {}} /></Row>
		{:else}
			<Row label={t("settings.music.youtube")} help={t("settings.music.youtubeHelp")}><Switch label={t("settings.music.youtube")} checked={music.allowYoutubeEmbed} onchange={allowYoutubeEmbed => set({ allowYoutubeEmbed })} /></Row>
		{/if}
	</Group>
	<Group title={t("settings.music.story")}>
		<Row label={t("settings.music.autoplay")} help={t("settings.music.autoplayHelp")}><Switch label={t("settings.music.autoplay")} checked={music.autoplayInStory} onchange={autoplayInStory => set({ autoplayInStory })} /></Row>
		<Row field label={t("settings.music.leave")}>
			<Select
				label={t("settings.music.leave")}
				value={music.onLeaveStory}
				options={[
					{ value: "pause", label: t("settings.music.leave.pause") },
					{ value: "keep", label: t("settings.music.leave.keep") },
				]}
				onchange={onLeaveStory => set({ onLeaveStory })}
			/>
		</Row>
		<PromptGroup label={t("prompts.of.bgm")} names={["bgm"]} />
	</Group>
	{/if}
</Section>

<style>
	.slide {
		display: flex;
		align-items: center;
		gap: var(--space-10);
	}
	output {
		min-width: var(--space-48);
		color: var(--color-text-soft);
		font: var(--text-body);
		font-variant-numeric: tabular-nums;
		text-align: right;
	}
</style>
