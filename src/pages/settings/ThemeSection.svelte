<script lang="ts">
	import type { ColorModeV1 } from "$/lib/bindings";
	import { dressed, shownMode, themes, wornId } from "$/app/appearance.svelte";
	import { GALLERY } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { PICTURED } from "$/lib/design/themes";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showInfo } from "$/ui/notices.svelte";
	import Picker from "$/ui/Picker.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import ThemeSwatch from "$/ui/ThemeSwatch.svelte";
	import DisguiseRows from "./DisguiseRows.svelte";
	import { platformOf } from "$/app/music";
	import ShimejiGroup from "./ShimejiGroup.svelte";
	import FontsGroup from "./FontsGroup.svelte";
	import Group from "./Group.svelte";
	import MessageLookGroup from "./MessageLookGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import ThemePage from "./ThemePage.svelte";
	import SnippetManager from "./SnippetManager.svelte";
	import { themeOf } from "$/app/themes";
	let managingSnippets = $state(false);
	import ThemesPage from "./ThemesPage.svelte";

	let { item }: { item?: string } = $props();
	const app = useApp();
	const editing = $derived(app.library.all("theme").find(i => i.id === item));
	const places = ["top_left", "top", "top_right", "bottom_left", "bottom", "bottom_right"] as const;
	/** Shows one there, to see where it is. */
	async function place(noticePlace: (typeof places)[number]) {
		await app.change({ noticePlace });
		showInfo(t("notices.here"));
	}
	const modes: ColorModeV1[] = ["system", "light", "dark"];
</script>

{#snippet swatch(id: string)}<ThemeSwatch theme={dressed(id, shownMode())} />{/snippet}

{#if editing}
	{#key editing.id}<ThemePage item={editing} />{/key}
{:else if item === GALLERY}
	<ThemesPage />
{:else}
	<Section title={t("settings.theme")}>
		{#if app.settings}
			<Group>
				<Row label={t("settings.mode")} help={t("settings.modeHelp")}>
					<RadioGroup
						label={t("settings.mode")}
						value={app.settings.colorMode}
						options={modes.map(value => ({ value, label: t(`settings.mode.${value}`), icon: value }))}
						onchange={colorMode => app.change({ colorMode })}
					/>
				</Row>
				<Row label={t("settings.theme")} help={app.notify?.disguiseMode ? t("theme.disguised") : undefined}>
					<div class="theme">
						<Picker label={t("settings.theme")} value={wornId(app.settings.theme)} lead={swatch} options={themes().map(x => ({ value: x.id, label: x.name }))} onchange={theme => app.change({ theme })} />
						<Button onclick={() => app.router.go({ page: "settings", tab: "theme", item: GALLERY })}>{t("side.manage")}</Button>
					</div>
				</Row>
				<DisguiseRows />
				<Row label={t("theme.snippetsAllowed")} help={t("theme.snippetCount", { count: String(app.library.all("theme").reduce((n, item) => n + (themeOf(item).snippets?.length ?? 0), 0)) })}><Button onclick={() => (managingSnippets = true)}>{t("side.manage")}</Button></Row>
				{#if managingSnippets}<SnippetManager onclose={() => (managingSnippets = false)} />{/if}
				{#if PICTURED.has(wornId(app.settings.theme))}<Row label={t("theme.picture")} help={t("theme.pictureHelp")}><Switch label={t("theme.picture")} checked={app.settings.themePicture} onchange={themePicture => app.change({ themePicture })} /></Row>{/if}
				{#if app.frame.window}<Row label={t("settings.frame")} help={t("settings.frameHelp")}><Switch label={t("settings.frame")} checked={app.settings.windowFrame} onchange={windowFrame => app.change({ windowFrame })} /></Row>{/if}
				<Row label={t("external.show")} help={t("external.showHelp")}><Switch label={t("external.show")} checked={app.settings.externalMedia} onchange={externalMedia => app.change({ externalMedia })} /></Row>
				<Row label={t("notices.place")} help={t("notices.placeHelp")}><Select label={t("notices.place")} value={app.settings.noticePlace} options={places.map(value => ({ value, label: t(`notices.place.${value}`) }))} onchange={place} /></Row>
			</Group>
			{#if app.frame.window && !app.transport.remote && platformOf() === "windows"}<ShimejiGroup />{/if}
			<FontsGroup settings={app.settings} />
			<MessageLookGroup look={app.settings.messageLook} />
		{/if}
	</Section>
{/if}

<style>
	.theme {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		width: var(--width-options);
		max-width: 100%;
		align-items: center;
		gap: var(--space-8);
	}
</style>
