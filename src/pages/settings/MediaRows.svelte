<script lang="ts">
	import type { MediaSettingsV1_Serialize as Media } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Row from "./Row.svelte";

	type Kind = "translation" | "speech" | "image";
	/** Choosing a provider is the consent to pay for it. Each call still waits for a press. */
	let { kind }: { kind: Kind } = $props();
	const app = useApp();
	const media = $derived(app.settings?.media);
	/** Speech and pictures need services that make them. */
	const able = { translation: null, speech: ["gemini", "vertex", "novelai"], image: ["gemini", "vertex", "novelai"] } as const;
	const languages = ["Korean", "English", "Japanese", "Chinese"] as const;
	const sizes = ["832x1216", "1216x832", "1024x1024"];
	const usable = $derived(app.providers.list.filter(p => !able[kind] || (able[kind] as readonly string[]).includes(p.providerKind)));
	const change = (patch: Partial<Media>) => app.change({ media: { ...media!, ...patch } });
	const chosen = $derived(media?.[kind].enabled && usable.some(p => p.id === media[kind].profileId) ? media[kind].profileId! : "");
	const name = $derived(t(`media.${kind}`));
	const pick = (profileId: string) => change({ [kind]: { ...media![kind], enabled: !!profileId, profileId: profileId || media![kind].profileId } });
</script>

{#if media}
	<Row label={name} help={t(usable.length ? `media.${kind}Help` : "media.noProvider")}><div class="wide"><Picker label={name} value={chosen} options={[{ value: "", label: t("memoryModel.none") }, ...usable.map(p => ({ value: p.id, label: p.name, detail: p.defaultModel }))]} onchange={pick} /></div></Row>
	{#if chosen}
		<Row label={t("media.modelOf", { name })} help={t("media.modelHelp")}><TextField bare label={t("media.modelOf", { name })} value={media[kind].model} onchange={e => change({ [kind]: { ...media[kind], model: e.currentTarget.value.trim() } })} /></Row>
		{#if kind === "translation"}
			<Row label={t("media.replies")}><Select label={t("media.replies")} value={media.translationLanguage} options={languages.map(value => ({ value, label: t(`translate.${value}`) }))} onchange={translationLanguage => change({ translationLanguage })} /></Row>
			<Row label={t("media.input")}><Select label={t("media.input")} value={media.inputLanguage} options={languages.map(value => ({ value, label: t(`translate.${value}`) }))} onchange={inputLanguage => change({ inputLanguage })} /></Row>
		{:else if kind === "speech"}
			<Row label={t("media.voice")} help={t("media.voiceHelp")}><TextField bare label={t("media.voice")} value={media.voice} onchange={e => change({ voice: e.currentTarget.value.trim() })} /></Row>
		{:else}
			<Row label={t("media.size")}><Select label={t("media.size")} value={`${media.imageWidth}x${media.imageHeight}`} options={[...new Set([...sizes, `${media.imageWidth}x${media.imageHeight}`])].map(value => ({ value, label: value.replace("x", " × ") }))} onchange={size => { const [imageWidth, imageHeight] = size.split("x").map(Number); void change({ imageWidth, imageHeight }); }} /></Row>
			<Row label={t("media.style")}><TextField bare label={t("media.style")} placeholder={t("media.stylePlaceholder")} value={media.imageStyle} onchange={e => change({ imageStyle: e.currentTarget.value.trim() })} /></Row>
			<Row label={t("media.negative")}><TextField bare label={t("media.negative")} value={media.imageNegative} onchange={e => change({ imageNegative: e.currentTarget.value.trim() })} /></Row>
		{/if}
	{/if}
{/if}

<style>
	.wide {
		width: 14rem;
	}
</style>
