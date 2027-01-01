<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { PICTURED } from "$/lib/design/themes";
	import { themes, wornId } from "../appearance.svelte";
	import { isPlain, lookOf, PLAIN, themeIdOf } from "../people";
	import { useApp } from "../state.svelte";
	import LookFields from "./LookFields.svelte";
	import Panel from "./Panel.svelte";

	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const own = $derived(themes().find(x => x.id === themeIdOf(story))?.id ?? "");
	const saved = $derived(lookOf(story));
	let look = $state(untrack(() => ({ ...lookOf(story) })));

	function save() {
		if (JSON.stringify(look) === JSON.stringify(saved)) return;
		void app.patchStoryMeta(story.id, { look: isPlain(look) ? undefined : $state.snapshot(look) });
	}
	const worn = $derived(own || wornId(app.settings?.theme ?? ""));
	autosave(() => JSON.stringify(look), save);
</script>

<Dialog title={t("look.text")} {onclose}>
	<Panel>
		<div class="fields">
			<LookFields bind:look />
			<p class="note">{t("look.help")}</p>
			{#if !isPlain(look)}<div><Button onclick={() => (look = { ...PLAIN })}><Icon name="refresh" small />{t("common.reset")}</Button></div>{/if}
			{#if app.settings && PICTURED.has(worn)}
				<div class="line"><span aria-hidden="true">{t("theme.picture")}</span><Switch label={t("theme.picture")} checked={app.settings.themePicture} onchange={themePicture => app.change({ themePicture })} /></div>
				<p class="note">{t("look.everywhere")}</p>
			{/if}
		</div>
	</Panel>
</Dialog>

<style>
	.fields {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.line {
		display: flex;
		align-items: center;
		justify-content: space-between;
		min-height: var(--height-property);
	}
</style>
