<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { ColorModeV1 } from "$/lib/bindings";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import FontsGroup from "./FontsGroup.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import ThemeGallery from "./ThemeGallery.svelte";

	const app = useApp();
	const modes: ColorModeV1[] = ["system", "light", "dark"];
</script>

<Section title={t("settings.theme")} lead={t("settings.themeLead")}>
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
		</Group>
		<Group title={t("settings.gallery")}>
			<ThemeGallery value={app.settings.theme} onchange={theme => app.change({ theme })} />
		</Group>
		<FontsGroup />
	{/if}
</Section>
