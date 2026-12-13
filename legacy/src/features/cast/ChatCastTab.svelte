<script lang="ts">
	// 대화 패널 "출연진" 탭 (M46·M48): 캐릭터 출연진(바로 고치기, 대화방에서 하나씩 끄기)과 대화방 출연진.
	// 다인봇 스위치는 없다: 나오는 출연진이 있으면 다인봇 (M48-3)
	import { _ } from "svelte-i18n";
	import type { RoomCast_Serialize as RoomCast } from "$ipc/bindings";
	import { HelpTip } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { castStore } from "$features/character/castStore.svelte";
	import CastList from "./CastList.svelte";
	import CastMemberItem from "./CastMemberItem.svelte";

	let { conversationId }: { conversationId: string } = $props();
	const src = { source: "cast" };
	let room = $state<RoomCast | null>(null);
	let openId = $state<string | null>(null);

	async function load() {
		room = await call(commands.getRoomCast(conversationId), { ...src, silent: true }).catch(() => null);
	}
	$effect(() => {
		void conversationId;
		void load();
	});

	async function setHere(memberId: string, on: boolean) {
		await call(commands.setRoomCastOff(conversationId, memberId, !on), src);
		castStore.forget();
		await load();
	}
	const characterMembers = $derived(room?.members.filter((m) => m.characterId) ?? []);
	const roomMembers = $derived(room?.members.filter((m) => m.conversationId) ?? []);
</script>

{#if room}
	<div class="chat-cast sc-chat-cast">
		{#if characterMembers.length}
			<section>
				<h3>{$_("cast.charCastTitle")}</h3>
				<ul class="char-members">
					{#each characterMembers as m (m.id)}
						<CastMemberItem
							member={m}
							open={openId === m.id}
							ontoggle={() => (openId = openId === m.id ? null : m.id)}
							onchange={load}
							here={{ on: !m.offHere, set: (v) => void setHere(m.id, v) }}
						/>
					{/each}
				</ul>
			</section>
		{/if}

		<section>
			<h3>{$_("cast.roomCastTitle")}<HelpTip text={$_("cast.roomCastHint")} /></h3>
			<CastList owner={{ conversationId }} members={roomMembers} onchange={load} />
		</section>
	</div>
{/if}

<style>
	.chat-cast {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h3 {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin: 0;
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.char-members {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
	}
</style>
