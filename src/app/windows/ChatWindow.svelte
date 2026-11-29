<script lang="ts">
	// 대화방 창 (5-I-3, ADR-037): 폰 대화방 하나. 같은 대화를 여러 창에 띄워도 창마다 대화 화면 상태를 따로 든다
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { getCurrentWindow } from "@tauri-apps/api/window";
	import PhoneRoom from "$features/phone/PhoneRoom.svelte";
	import { phone } from "$features/phone/phone.svelte";
	import { library } from "$features/character/library.svelte";
	import { Spinner } from "$shared/ui";

	let { convId }: { convId: string } = $props();
	let ready = $state(false);
	const conv = $derived(library.conversation(convId) ?? null);

	onMount(async () => {
		await phone.init();
		ready = true;
	});

	function close() {
		if (__IS_TAURI__) void getCurrentWindow().close();
	}
</script>

{#if !ready}
	<div class="center"><Spinner /></div>
{:else if conv}
	<div class="room"><PhoneRoom {conv} onback={close} windowed /></div>
{:else}
	<p class="center">{$_("phoneUi.chatGone")}</p>
{/if}

<style>
	.room {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}
	.center {
		display: grid;
		place-items: center;
		flex: 1;
		color: var(--text-muted);
	}
</style>
