<script lang="ts">
	// 한 주인(캐릭터 또는 대화방)의 출연진 목록과 새 출연진 더하기 (M46)
	import { _ } from "svelte-i18n";
	import { Plus } from "@lucide/svelte";
	import { Button, Input } from "$shared/ui";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import CastMemberItem from "./CastMemberItem.svelte";
	import { castEditor, isValidName } from "./cast.svelte";

	interface Props {
		owner: { characterId?: string; conversationId?: string };
		members: CastMember[];
		/** 더하기·저장·삭제 뒤 (목록 다시 읽기) */
		onchange: () => void;
	}
	let { owner, members, onchange }: Props = $props();

	let openId = $state<string | null>(null);
	let newName = $state("");
	let adding = $state(false);

	async function add() {
		const name = newName.trim();
		if (!isValidName(name) || adding) return;
		adding = true;
		try {
			const m = await castEditor.create(owner, name);
			newName = "";
			openId = m.id;
			onchange();
		} finally {
			adding = false;
		}
	}
</script>

<div class="cast-list sc-cast-list">
	{#if members.length}
		<ul>
			{#each members as m (m.id)}
				<CastMemberItem member={m} open={openId === m.id} ontoggle={() => (openId = openId === m.id ? null : m.id)} {onchange} />
			{/each}
		</ul>
	{/if}
	<form
		class="add"
		onsubmit={(e) => {
			e.preventDefault();
			void add();
		}}
	>
		<Input bind:value={newName} placeholder={$_("cast.newPlaceholder")} aria-label={$_("cast.newAria")} maxlength={24} invalid={!!newName.trim() && !isValidName(newName)} />
		<Button type="submit" size="sm" loading={adding} disabled={!isValidName(newName)}>{#snippet icon()}<Plus />{/snippet}{$_("cast.add")}</Button>
	</form>
</div>

<style>
	.cast-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
	}
	.add {
		display: flex;
		gap: var(--space-2);
	}
	.add > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
</style>
