<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import ThemeGallery from "$/pages/settings/ThemeGallery.svelte";
	import { themes, wornId } from "../appearance.svelte";
	import { isPlain, lookOf, PLAIN, themeIdOf } from "../people";
	import { useApp } from "../state.svelte";
	import LookFields from "./LookFields.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const own = $derived(themes().find(x => x.id === themeIdOf(story))?.id ?? "");
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: isPlain(look) ? undefined : $state.snapshot(look) });
	}
	autosave(() => JSON.stringify(look), save);
</script>

<Panel>
	<section>
		<h2>{t("settings.theme")}</h2>
		{#if app.notify?.disguiseMode}<p class="note">{t("theme.disguised")}</p>{/if}
		<ThemeGallery value={own} app={wornId(app.settings?.theme ?? "")} onchange={id => app.patchStoryMeta(story.id, { theme: id || undefined })} />
	</section>
	<hr />
	<section><h2>{t("look.text")}</h2><LookFields bind:look /></section>
	<p class="note">{t("look.help")}</p>
	<Button disabled={isPlain(look)} onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button>
</Panel>
