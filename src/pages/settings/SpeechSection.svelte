<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import MediaGroup from "./MediaGroup.svelte";
	import Section from "./Section.svelte";
</script>

<Section title={t("settings.speech")} lead={t("settings.speechLead")}>
	<MediaGroup kind="speech" />
</Section>
