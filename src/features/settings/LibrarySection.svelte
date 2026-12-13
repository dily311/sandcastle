<script lang="ts">
	import { _ } from "svelte-i18n";
	import { drops, extOf, storeFile } from "$/app/drop.svelte";
	import ImportButton from "$/features/library/ImportButton.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	let importBtn: ReturnType<typeof ImportButton> | undefined = $state();

	const DROP_EXT = ["png", "json", "charx"];
	$effect(() =>
		drops.register({
			label: $_("settings.library.dropLabel"),
			hint: $_("settings.library.dropHint"),
			accept: (f) => DROP_EXT.includes(extOf(f)),
			ondrop: async (files) => {
				const paths = await Promise.all(files.map((f) => storeFile(f)));
				await importBtn?.importPaths(paths);
			},
		}),
	);
</script>

<Section title={$_("settings.library.title")} lead={$_("settings.library.lead")}>
	<Group>
		<Row label={$_("settings.library.importLabel")} desc={$_("settings.library.importDesc")} nowrap>
			<ImportButton bind:this={importBtn} />
		</Row>
	</Group>
</Section>
