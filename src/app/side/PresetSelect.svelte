<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Select from "$/ui/Select.svelte";
	import { useApp } from "../state.svelte";

	let { story }: { story: Story } = $props();
	const { library } = useApp();
	const presets = $derived([...library.of("preset", "global"), ...library.of("preset", "story", story.id)]);
	/** One that was deleted no longer counts. */
	const value = $derived(library.get(library.binding(story.id)?.presetId)?.id ?? "");
</script>

<Select fill label={t("side.preset")} {value} options={[{ value: "", label: t("side.noPreset") }, ...presets.map(p => ({ value: p.id, label: p.name }))]} onchange={id => library.bind(story.id, { presetId: id || null })} />
