<script lang="ts">
	// 새 폰 채팅방의 기본 API·모델·프리셋 (대화에 따로 고르지 않았을 때). 설정 > 폰과 폰 화면 오른쪽 패널(대화방 밖의 개요)이 같이 씀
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
	<label class="field"
		><span>API <small>{$_("phoneExtra.apiRoomPriority")}</small></span>
		<Select value={plug.phone.apiProfileId ?? ""} options={chatApiOptions($_("phoneExtra.appDefaultApi"))} onchange={(e) => save("phone", { apiProfileId: orNull(e.currentTarget.value) })} />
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
{/if}

<style>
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
