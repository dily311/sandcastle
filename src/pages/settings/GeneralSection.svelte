<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Select from "$/ui/Select.svelte";
	import Group from "./Group.svelte";
	import MusicGroup from "./MusicGroup.svelte";
	import NotifyGroup from "./NotifyGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
</script>

<Section title={t("settings.general")}>
	{#if app.settings}
		<Group>
			<Row label={t("settings.language")} help={t("settings.languageHelp")}>
				<Select
					label={t("settings.language")}
					value={app.settings.language}
					options={[
						{ value: "ko", label: "한국어" },
						{ value: "en", label: "English" },
					]}
					onchange={language => app.change({ language })}
				/>
			</Row>
		</Group>
		<NotifyGroup />
		<MusicGroup />
		<Group title={t("settings.info")}>
			<Row label={t("settings.version")}>{app.tasks.health?.appVersion}</Row>
		</Group>
	{/if}
</Section>
