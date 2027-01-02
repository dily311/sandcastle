<script lang="ts">
	import type { ProviderProfileV1_Serialize as Profile, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import ModelPicker from "$/pages/settings/ModelPicker.svelte";
	import Popover from "$/ui/Popover.svelte";
	import { useApp } from "../state.svelte";

	let { story, choice }: { story: Story; choice: { profile: Profile; model: string } } = $props();
	const app = useApp();
</script>

<Popover label="{t('providers.model')}: {choice.model}" icon="down" role="dialog" changes>
	{#snippet button()}<span class="now">{choice.model}</span>{/snippet}
	{#snippet children(close)}
		<ModelPicker
			floating
			profile={choice.profile}
			current={choice.model}
			onpick={model => {
				close();
				void app.setGeneration(story.id, choice.profile.id, model.id, model);
			}}
		/>
	{/snippet}
</Popover>

<style>
	.now {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
