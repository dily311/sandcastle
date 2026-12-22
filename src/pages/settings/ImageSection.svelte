<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import MediaGroup from "./MediaGroup.svelte";
	import Section from "./Section.svelte";
</script>

<Section title={t("settings.image")} lead={t("settings.imageLead")}>
	<MediaGroup kind="image" />
</Section>
