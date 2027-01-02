<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Section from "./Section.svelte";
	import ShimejiGroup from "./ShimejiGroup.svelte";
</script>

<Section title={t("shimeji.title")}>
	<ShimejiGroup />
</Section>
