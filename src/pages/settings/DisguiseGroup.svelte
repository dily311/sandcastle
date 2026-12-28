<script lang="ts">
	import { themes } from "$/app/appearance.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	/** Makes the app pass for something else, on screen and in what it announces. */
	const app = useApp();
	const notify = $derived(app.notify);
	const saveWords = (key: "disguiseTitle" | "disguiseBody") => (e: Event) => void app.changeNotify({ [key]: (e.currentTarget as HTMLInputElement).value });
</script>

{#if app.settings && notify}
	<Group title={t("notify.disguise")}>
		<Row label={t("notify.disguise")} help={t("notify.disguiseHelp")}><Switch label={t("notify.disguise")} checked={notify.disguiseMode} onchange={disguiseMode => app.changeNotify({ disguiseMode })} /></Row>
		{#if notify.disguiseMode}
			<Row label={t("notify.disguiseTheme")}><Select label={t("notify.disguiseTheme")} value={app.settings.disguiseTheme} options={themes().map(x => ({ value: x.id, label: x.name }))} onchange={disguiseTheme => app.change({ disguiseTheme })} /></Row>
			<div class="words">
				<TextField label={t("notify.disguiseTitle")} value={notify.disguiseTitle} onchange={saveWords("disguiseTitle")} />
				<TextField label={t("notify.disguiseBody")} value={notify.disguiseBody} onchange={saveWords("disguiseBody")} />
			</div>
		{/if}
	</Group>
{/if}

<style>
	.words {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding-bottom: var(--space-12);
	}
</style>
