<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Picker from "$/ui/Picker.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	/** Choosing a model is the consent to pay for it. */
	const app = useApp();
	const chosen = $derived(app.settings?.memoryModel);
	/** NovelAI wants a person to start every call. */
	const usable = $derived(app.providers.list.filter(p => p.providerKind !== "novelai"));
	const active = $derived(chosen && usable.some(p => p.id === chosen.profileId) ? chosen : null);
	const options = $derived([{ value: "", label: t("memoryModel.none") }, ...usable.map(p => ({ value: p.id, label: p.name, detail: p.defaultModel }))]);
</script>

<Group title={t("memoryModel.title")}>
	<Row label={t("settings.providers")} help={t("memoryModel.help")}><div class="wide"><Picker label={t("memoryModel.title")} value={active?.profileId ?? ""} {options} onchange={profileId => app.change({ memoryModel: profileId ? { profileId, model: "" } : null })} /></div></Row>
	{#if active}
		<Row label={t("providers.model")} help={t("media.modelHelp")}><TextField bare label={t("providers.model")} value={active.model} onchange={e => app.change({ memoryModel: { ...active, model: e.currentTarget.value.trim() } })} /></Row>
	{/if}
</Group>

<style>
	.wide {
		width: 14rem;
	}
</style>
