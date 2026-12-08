<script lang="ts">
	// 대화 패널 "출연진" 탭 (M46): 이 대화방의 다인봇 스위치, 캐릭터 출연진(대화방에서 하나씩 끄기), 대화방 출연진
	import { _ } from "svelte-i18n";
	import { Avatar, Badge, Segmented, Switch } from "$shared/ui";
	import type { RoomCast_Serialize as RoomCast } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { castStore } from "$features/character/castStore.svelte";
	import CastList from "./CastList.svelte";

	let { conversationId }: { conversationId: string } = $props();
	const src = { source: "cast" };
	let room = $state<RoomCast | null>(null);

	async function load() {
		room = await call(commands.getRoomCast(conversationId), { ...src, silent: true }).catch(() => null);
	}
	$effect(() => {
		void conversationId;
		void load();
	});

	type Mode = "follow" | "on" | "off";
	const mode = $derived<Mode>(room?.conversationEnabled == null ? "follow" : room.conversationEnabled ? "on" : "off");
	async function setMode(m: Mode) {
		await call(commands.setConversationMultiChar(conversationId, m === "follow" ? null : m === "on"), src);
		castStore.forget();
		await load();
	}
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
		<section>
			<Segmented
				label={$_("cast.roomSwitchLabel")}
				value={mode}
				options={[
					{ value: "follow", label: $_(room.characterEnabled ? "cast.modeFollowOn" : "cast.modeFollowOff") },
					{ value: "on", label: $_("cast.modeOn") },
					{ value: "off", label: $_("cast.modeOff") },
				]}
				onchange={(m) => void setMode(m)}
			/>
			<p class="hint">{room.enabled ? $_("cast.roomOnHint") : $_("cast.roomOffHint")}</p>
		</section>

		<section>
			<h3>{$_("cast.charCastTitle")}</h3>
			{#if characterMembers.length}
				<ul class="char-members">
					{#each characterMembers as m (m.id)}
						<li class:off={!m.enabled || m.offHere}>
							<Avatar name={m.name} src={fileSrc(m.avatar)} color={m.color} size={28} />
							<span class="name">{m.name}</span>
							{#if !m.enabled}
								<Badge>{$_("cast.offInCharacter")}</Badge>
							{:else}
								<Switch checked={!m.offHere} label={$_("cast.hereAria", { values: { name: m.name } })} hideLabel onchange={(v) => void setHere(m.id, v)} />
							{/if}
						</li>
					{/each}
				</ul>
			{:else}
				<p class="hint">{$_("cast.charCastEmpty")}</p>
			{/if}
		</section>

		<section>
			<h3>{$_("cast.roomCastTitle")}</h3>
			<p class="hint">{$_("cast.roomCastHint")}</p>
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
		margin: 0;
		font-size: var(--text-sm);
		font-weight: 600;
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.char-members {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.char-members li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-1) 0;
	}
	.char-members li.off .name {
		color: var(--text-faint);
	}
	.name {
		flex: 1;
		min-width: 0;
		font-size: var(--text-sm);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
</style>
