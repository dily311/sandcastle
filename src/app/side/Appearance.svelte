<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import { isPlain, lookOf, PLAIN } from "../people";
	import { useApp } from "../state.svelte";
	import LookFields from "./LookFields.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: isPlain(look) ? undefined : $state.snapshot(look) });
	}
	autosave(() => JSON.stringify(look), save);
</script>

<Panel>
	<section><h2>{t("look.text")}</h2><LookFields bind:look /></section>
	<p class="note">{t("look.help")}</p>
	<Button disabled={isPlain(look)} onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button>
</Panel>
