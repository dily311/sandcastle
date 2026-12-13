<script lang="ts">
	import { onMount } from "svelte";
	import { call } from "$shared/ipc/client";
	import CastList from "./CastList.svelte";
	import { castImportRequest, invokeListCharacterCast, type CastMember } from "./cast.svelte";

	let { characterId }: { characterId: string } = $props();
	const src = { source: "cast" };
	let members = $state<CastMember[]>([]);
	// svelte-ignore state_referenced_locally
	const autoImport = castImportRequest.characterId === characterId;
	if (autoImport) castImportRequest.characterId = null;

	async function load() {
		try {
			const list = await call(invokeListCharacterCast(characterId), { ...src, silent: true });
			members = Array.isArray(list) ? list : [];
		} catch {
			members = [];
		}
	}
	onMount(load);
</script>

<CastList owner={{ characterId }} {members} onchange={load} {autoImport} />
