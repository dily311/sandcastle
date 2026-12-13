<script lang="ts">
	import { _ } from "svelte-i18n";
	import ImportButton from "$/features/library/ImportButton.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
</script>

<Section title={$_("settings.library.title")} lead={$_("settings.library.lead")}>
	<Group>
		<Row label={$_("settings.library.importLabel")} desc={$_("settings.library.importDesc")} nowrap>
			<ImportButton />
		</Row>
	</Group>
</Section>
