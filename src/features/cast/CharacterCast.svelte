<script lang="ts">
	// 캐릭터 편집의 "다인봇 출연진" (M46): 다인봇 스위치와 이 캐릭터의 출연진. 저장 버튼과 상관없이 바로 저장된다
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Switch } from "$shared/ui";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { castStore } from "$features/character/castStore.svelte";
	import CastList from "./CastList.svelte";
	import { castImportRequest } from "./cast.svelte";

	let { characterId }: { characterId: string } = $props();
	const src = { source: "cast" };
	let enabled = $state(false);
	let members = $state<CastMember[]>([]);
	// svelte-ignore state_referenced_locally
	const autoImport = castImportRequest.characterId === characterId;
	if (autoImport) castImportRequest.characterId = null;

	async function load() {
		members = await call(commands.listCharacterCast(characterId), { ...src, silent: true }).catch(() => []);
	}
	onMount(async () => {
		enabled = await call(commands.getCharacterMultiChar(characterId), { ...src, silent: true }).catch(() => false);
		await load();
	});
	async function toggle(v: boolean) {
		await call(commands.setCharacterMultiChar(characterId, v), src).catch(() => (enabled = !v));
		castStore.forget();
	}
</script>

<div class="character-cast">
	<Switch bind:checked={enabled} label={$_("cast.charSwitch")} description={$_("cast.charSwitchDesc")} onchange={toggle} />
	<CastList owner={{ characterId }} {members} onchange={load} {autoImport} />
</div>

<style>
	.character-cast {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
</style>
