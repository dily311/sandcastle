<script lang="ts">
	import { _ } from "svelte-i18n";
	import { HelpTip } from "$shared/ui";
	import { call } from "$shared/ipc/client";
	import { castStore } from "$/features/character/castStore.svelte";
	import CastList from "./CastList.svelte";
	import CastMemberItem from "./CastMemberItem.svelte";
	import { invokeGetRoomCast, invokeSetRoomCastOff, type RoomCast } from "./cast.svelte";

	let { conversationId, onchange }: { conversationId: string; onchange?: () => void } = $props();
	const src = { source: "cast" };
	let room = $state<RoomCast | null>(null);
	let openId = $state<string | null>(null);

	async function load() {
		try {
			const res = await call(invokeGetRoomCast(conversationId), { ...src, silent: true });
			room = res && Array.isArray(res.members) ? res : { enabled: false, members: [] };
		} catch {
			room = { enabled: false, members: [] };
		}
	}
	$effect(() => {
		void conversationId;
		void load();
	});

	async function handleChange() {
		await load();
		onchange?.();
	}

	async function setHere(memberId: string, on: boolean) {
		await call(invokeSetRoomCastOff(conversationId, memberId, !on), src);
		castStore.forget();
		await handleChange();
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
							onchange={handleChange}
							here={{ on: !m.offHere, set: (v) => void setHere(m.id, v) }}
						/>
					{/each}
				</ul>
			</section>
		{/if}

		<section>
			<h3>{$_("cast.roomCastTitle")}<HelpTip text={$_("cast.roomCastHint")} /></h3>
			<CastList owner={{ conversationId }} members={roomMembers} onchange={handleChange} />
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
