<script lang="ts">
	import UtilMacroNote from "$features/character/UtilMacroNote.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronRight } from "@lucide/svelte";
	import { Button, Input, Select, Switch } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import PromptSlotEditor from "./PromptSlotEditor.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { apiOptions, chatApiOptions, current, ensureLoaded, orNull, save } from "./pluginSettingForm.svelte";

	let presetCount = $state(0);
	onMount(() => {
		ensureLoaded();
		void call(commands.listAllImages(), { source: "imagegen", silent: true })
			.then((list) => (presetCount = list.filter((i) => i.tags.includes("preset")).length))
			.catch(() => {});
	});

	const cur = $derived(current());
	const profile = $derived(library.apis.find((a) => a.id === cur?.imageGen.apiProfileId));
	const nai = $derived(profile?.formatType === "novelai");

	const MODELS = $derived(
		nai ? ["nai-diffusion-4-5-full", "nai-diffusion-4-5-curated", "nai-diffusion-4-full", "nai-diffusion-4-curated-preview", "nai-diffusion-3"] : ["gpt-image-1", "dall-e-3", "dall-e-2"],
	);
	const SIZES = $derived(nai ? ["832x1216", "1216x832", "1024x1024", "640x640", "512x768", "768x512"] : ["1024x1024", "1024x1536", "1536x1024", "512x512", "auto"]);
	const opts = (list: string[]) => list.map((v) => ({ value: v, label: v }));
</script>

<Section title={$_("settings.imageGenSec.title")} lead={$_("settings.imageGenSec.lead")}>
	{#if cur}
		<Group title={$_("settings.imageGenSec.apiGroup")}>
			<Row label={$_("settings.imageGenSec.api")} desc={$_("settings.imageGenSec.apiDesc")}>
				<Select value={cur.imageGen.apiProfileId ?? ""} options={apiOptions($_("settings.chatSec.notSelected"), ["novelai", "openai"])} onchange={(e) => save("imageGen", { apiProfileId: orNull(e.currentTarget.value) })} />
			</Row>
			<Row label={$_("settings.imageGenSec.model")}>
				{#if MODELS.includes(cur.imageGen.model)}
					<Select value={cur.imageGen.model} options={opts(MODELS)} onchange={(e) => save("imageGen", { model: e.currentTarget.value })} />
				{:else}
					<div class="pair">
						<Input value={cur.imageGen.model} onchange={(e) => save("imageGen", { model: e.currentTarget.value.trim() })} />
						<Button size="sm" variant="ghost" onclick={() => save("imageGen", { model: MODELS[0] })}>{$_("common.default")}</Button>
					</div>
				{/if}
			</Row>
			<Row label={$_("settings.imageGenSec.size")}>
				<Select value={cur.imageGen.size} options={opts(SIZES.includes(cur.imageGen.size) ? SIZES : [cur.imageGen.size, ...SIZES])} onchange={(e) => save("imageGen", { size: e.currentTarget.value })} />
			</Row>
			<Row label={$_("settings.imageGenSec.promptApi")} desc={$_("settings.imageGenSec.promptApiDesc")}>
				<Select value={cur.imageGen.promptApiProfileId ?? ""} options={chatApiOptions($_("settings.summarySec.chatApi"))} onchange={(e) => save("imageGen", { promptApiProfileId: orNull(e.currentTarget.value) })} />
			</Row>
			{#if cur.imageGen.promptApiProfileId}
				<Row label={$_("settings.imageGenSec.promptModel")} desc={$_("settings.summarySec.modelDesc")}>
					<ModelPicker profile={library.apis.find((a) => a.id === cur.imageGen.promptApiProfileId)} value={cur.imageGen.promptModel || null} onchange={(m) => save("imageGen", { promptModel: m ?? "" })} label={$_("settings.imageGenSec.promptModel")} />
				</Row>
			{/if}
			<Row label={$_("settings.imageGenSec.aiPrompt")} desc={$_("settings.imageGenSec.aiPromptDesc")} nowrap>
				<Switch checked={cur.imageGen.aiPrompt} label={$_("settings.imageGenSec.aiPrompt")} hideLabel onchange={(v) => save("imageGen", { aiPrompt: v })} />
			</Row>
		</Group>

		<Group title={$_("settings.imageGenSec.presetGroup")}>
			<Row label={$_("settings.imageGenSec.presetRow")} desc={$_("settings.imageGenSec.presetManageDesc", { values: { count: presetCount } })}>
				<Button size="sm" variant="secondary" onclick={() => nav.go({ page: "settings", tab: "imagegen", edit: "presets" })}>
					{$_("settings.dataSec.manageBtn")}
					{#snippet icon()}<ChevronRight />{/snippet}
				</Button>
			</Row>
			{#if nai}
				<Row label={$_("settings.imageGenSec.quality")} desc={$_("settings.imageGenSec.qualityDesc")}>
					<Select value={cur.imageGen.quality ?? "standard"} options={[{ value: "standard", label: $_("common.default") }, { value: "light", label: $_("settings.imageGenSec.qualityLight") }, { value: "none", label: $_("common.none") }]} onchange={(e) => save("imageGen", { quality: e.currentTarget.value })} />
				</Row>
			{/if}
		</Group>

		<Group title={$_("settings.more2.autoImageGroup")}>
			<Row label={$_("settings.imageGenSec.autoGenerate")} desc={$_("settings.imageGenSec.autoGenerateDesc")} nowrap>
				<Switch checked={!!cur.imageGen.autoGenerate} label={$_("settings.imageGenSec.autoGenerate")} hideLabel onchange={(v) => save("imageGen", { autoGenerate: v })} />
			</Row>
			{#if cur.imageGen.autoGenerate}
				<UtilMacroNote presetId={appSetting.value?.selectedPreset ?? null} macro="auto_image" />
				<PromptSlotEditor key="autoImage" desc={$_("settings.more2.autoImageDesc")} vars={$_("settings.more2.autoImageVars")} />
			{/if}
		</Group>
		<Group title={$_("settings.more2.imagePromptGroup")}>
			<PromptSlotEditor key={nai ? "imagePromptNai" : "imagePrompt"} desc={nai ? $_("settings.more2.imagePromptNaiDesc") : $_("settings.more2.imagePromptDesc")} />
		</Group>
	{/if}
</Section>

<style>
	.pair {
		display: flex;
		gap: var(--space-2);
		align-items: center;
		max-width: 100%;
	}
	.pair > :global(input),
	.pair > :global(.input) {
		min-width: 0;
	}
</style>
