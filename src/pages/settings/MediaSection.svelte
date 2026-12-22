<script lang="ts">
	import type { MediaSettingsV1_Serialize as Media } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Picker from "$/ui/Picker.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	/** Turning one on is the consent to pay for it. Each call still waits for a press. */
	const app = useApp();
	const media = $derived(app.settings?.media);
	const kinds = ["translation", "speech", "image"] as const;
	/** Speech and pictures need services that make them. */
	const able = { translation: null, speech: ["gemini", "vertex", "novelai"], image: ["gemini", "vertex", "novelai"] } as const;
	const languages = ["Korean", "English", "Japanese", "Chinese"] as const;
	const sizes = ["832x1216", "1216x832", "1024x1024"];
	const profiles = (kind: (typeof kinds)[number]) => app.providers.list.filter(p => !able[kind] || (able[kind] as readonly string[]).includes(p.providerKind));
	const change = (patch: Partial<Media>) => app.change({ media: { ...media!, ...patch } });
	function turn(kind: (typeof kinds)[number], enabled: boolean) {
		const usable = profiles(kind);
		const profileId = usable.some(p => p.id === media![kind].profileId) ? media![kind].profileId : (usable[0]?.id ?? null);
		void change({ [kind]: { ...media![kind], enabled, profileId } });
	}
</script>

<Section title={t("settings.media")} lead={t("settings.mediaLead")}>
	{#if media}
		{#each kinds as kind (kind)}
			{@const usable = profiles(kind)}
			<Group>
				<Row label={t(`media.${kind}`)} help={t(usable.length ? `media.${kind}Help` : "media.noProvider")}><Switch label={t(`media.${kind}`)} checked={media[kind].enabled} onchange={on => usable.length && turn(kind, on)} /></Row>
				{#if media[kind].enabled}
					<Row label={t("settings.providers")}><div class="wide"><Picker label={t("settings.providers")} value={media[kind].profileId ?? ""} options={usable.map(p => ({ value: p.id, label: p.name, detail: p.defaultModel }))} onchange={profileId => change({ [kind]: { ...media[kind], profileId } })} /></div></Row>
					<Row label={t("providers.model")} help={t("media.modelHelp")}><TextField bare label={t("providers.model")} value={media[kind].model} onchange={e => change({ [kind]: { ...media[kind], model: e.currentTarget.value.trim() } })} /></Row>
					{#if kind === "translation"}
						<Row label={t("media.replies")}><Select label={t("media.replies")} value={media.translationLanguage} options={languages.map(value => ({ value, label: t(`translate.${value}`) }))} onchange={translationLanguage => change({ translationLanguage })} /></Row>
						<Row label={t("media.input")}><Select label={t("media.input")} value={media.inputLanguage} options={languages.map(value => ({ value, label: t(`translate.${value}`) }))} onchange={inputLanguage => change({ inputLanguage })} /></Row>
					{:else if kind === "speech"}
						<Row label={t("media.voice")} help={t("media.voiceHelp")}><TextField bare label={t("media.voice")} value={media.voice} onchange={e => change({ voice: e.currentTarget.value.trim() })} /></Row>
					{:else}
						<Row label={t("media.size")}><Select label={t("media.size")} value={`${media.imageWidth}x${media.imageHeight}`} options={[...new Set([...sizes, `${media.imageWidth}x${media.imageHeight}`])].map(value => ({ value, label: value.replace("x", " × ") }))} onchange={size => { const [imageWidth, imageHeight] = size.split("x").map(Number); void change({ imageWidth, imageHeight }); }} /></Row>
						<div class="words">
							<TextField label={t("media.style")} placeholder={t("media.stylePlaceholder")} value={media.imageStyle} onchange={e => change({ imageStyle: e.currentTarget.value.trim() })} />
							<TextField label={t("media.negative")} value={media.imageNegative} onchange={e => change({ imageNegative: e.currentTarget.value.trim() })} />
						</div>
					{/if}
				{/if}
			</Group>
		{/each}
	{/if}
</Section>

<style>
	.wide {
		width: 14rem;
	}
	.words {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-2) 0 var(--space-3);
	}
</style>
