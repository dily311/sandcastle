<script lang="ts">
	// 폰 API (M47-3): 폰 대화의 기본 API·모델·프리셋(대화에 따로 고르지 않았을 때)과 SNS의 API·모델.
	// 전역 설정이라 모든 폰에 적용된다. 설정 > 폰, 폰 설정 앱, 대화방 폰 설정 앱, 메신저 톱니에서 같은 화면을 쓴다.
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Pencil } from "@lucide/svelte";
	import { IconButton, Select } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import { chatApiOptions, current, ensureLoaded, orNull, save } from "$features/settings/pluginSettingForm.svelte";

	/** 프리셋 옆 연필: 컨텍스트 탭으로 (패널에서만) */
	let { onpreset }: { onpreset?: () => void } = $props();
	onMount(ensureLoaded);
	const plug = $derived(current());
	const presetOptions = $derived([{ value: "", label: $_("phoneExtra.appDefaultPreset") }, ...library.presets.map((p) => ({ value: p.id, label: p.name }))]);
</script>

{#if plug}
	<p class="all">{$_("phoneExtra.apiAllPhones")}</p>
	<h5>{$_("phoneExtra.messagesPart")}</h5>
	<label class="field"
		><span>API <small>{$_("phoneExtra.apiRoomPriority")}</small></span>
		<Select value={plug.phone.apiProfileId ?? ""} options={chatApiOptions($_("phoneExtra.appDefaultApi"))} onchange={(e) => save("phone", { apiProfileId: orNull(e.currentTarget.value), model: "" })} />
	</label>
	{#if plug.phone.apiProfileId}
		<label class="field"
			><span>{$_("phoneExtra.modelLabel")} <small>{$_("phoneExtra.modelDefaultHint")}</small></span>
			<ModelPicker profile={library.apis.find((a) => a.id === plug?.phone.apiProfileId)} value={plug.phone.model || null} onchange={(m) => save("phone", { model: m ?? "" })} label={$_("phoneExtra.modelAria")} />
		</label>
	{/if}
	<div class="field">
		<span>{$_("phoneExtra.presetLabel")} <small>{$_("phoneExtra.presetHint")}</small></span>
		<div class="with-btn">
			<Select value={plug.phone.presetId ?? ""} options={presetOptions} aria-label={$_("phoneExtra.presetLabel")} onchange={(e) => save("phone", { presetId: orNull(e.currentTarget.value) })} />
			{#if onpreset}<IconButton label={$_("chatPanel.quickEditPresetAria")} size="sm" onclick={onpreset}><Pencil /></IconButton>{/if}
		</div>
	</div>
	<h5>{$_("phoneExtra.snsPart")}</h5>
	<label class="field"
		><span>API</span>
		<Select value={plug.sns.apiProfileId ?? ""} options={chatApiOptions($_("phoneExtra.snsSameApi"))} onchange={(e) => save("sns", { apiProfileId: orNull(e.currentTarget.value), model: "" })} />
	</label>
	{#if plug.sns.apiProfileId}
		<label class="field"
			><span>{$_("phoneExtra.modelLabel")} <small>{$_("phoneExtra.modelDefaultHint")}</small></span>
			<ModelPicker profile={library.apis.find((a) => a.id === plug?.sns.apiProfileId)} value={plug.sns.model || null} onchange={(m) => save("sns", { model: m ?? "" })} label={$_("phoneExtra.snsModelAria")} />
		</label>
	{/if}
{/if}

<style>
	.all {
		margin: 0;
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	h5 {
		margin: var(--space-2) 0 0;
		font-size: var(--text-sm);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-sm);
	}
	.field small {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.with-btn {
		display: flex;
		align-items: center;
		gap: 2px;
	}
	.with-btn > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
</style>
