<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { ProviderProfileV1_Serialize as Profile } from "$/lib/bindings";
	import { showError } from "$/ui/notices.svelte";
	import Popover from "$/ui/Popover.svelte";
	import ModelPicker from "./ModelPicker.svelte";

	/** Chooses a model of one provider. Empty is the model the provider has of its own. */
	let { label, profile, value, fits, known, onchange }: { label: string; profile: Profile; value: string; fits?: (id: string) => boolean; known?: readonly string[]; onchange: (model: string) => void } = $props();
	const app = useApp();
	const usual = $derived(t("media.usualModel", { model: profile.defaultModel }));
</script>

<Popover label="{label}: {value || usual}" icon="down" role="dialog" changes>
	{#snippet button()}<span>{value || usual}</span>{/snippet}
	{#snippet children(close)}
		<ModelPicker
			floating
			adds
			{profile}
			{fits}
			{known}
			current={value}
			{usual}
			onusual={() => (close(), onchange(""))}
			onpick={async model => {
				close();
				try {
					await app.providers.keepPrice(profile.id, model);
					onchange(model.id);
				} catch (error) {
					showError(t("error.save"), error);
				}
			}}
		/>
	{/snippet}
</Popover>

<style>
	span {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
