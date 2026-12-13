<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ArrowLeft } from "@lucide/svelte";
	import { Button } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import Section from "./Section.svelte";
	import TrashGroup from "./TrashGroup.svelte";
</script>

<Section title={$_("settings.trash.title")} lead={$_("settings.dataSec.trashManageDesc")}>
	{#snippet actions()}
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "data" })}>{#snippet icon()}<ArrowLeft />{/snippet}{$_("common.back")}</Button>
	{/snippet}
	<TrashGroup onrestored={() => library.load()} />
</Section>
