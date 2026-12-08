<script lang="ts">
	// 캐릭터 편집의 "다인봇 출연진" (M46): 이 캐릭터의 출연진. 저장 버튼과 상관없이 바로 저장된다.
	// 켜진 출연진이 있으면 다인봇 (스위치 없음, M48-3)
	import { onMount } from "svelte";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import CastList from "./CastList.svelte";
	import { castImportRequest } from "./cast.svelte";

	let { characterId }: { characterId: string } = $props();
	const src = { source: "cast" };
	let members = $state<CastMember[]>([]);
	// svelte-ignore state_referenced_locally
	const autoImport = castImportRequest.characterId === characterId;
	if (autoImport) castImportRequest.characterId = null;

	async function load() {
		members = await call(commands.listCharacterCast(characterId), { ...src, silent: true }).catch(() => []);
	}
	onMount(load);
</script>

<CastList owner={{ characterId }} {members} onchange={load} {autoImport} />
