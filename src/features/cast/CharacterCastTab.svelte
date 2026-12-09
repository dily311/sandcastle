<script lang="ts">
	// 캐릭터 페이지 "출연진" 탭 (M48-9, M50-6): 캐릭터 목록 같은 카드, 편집 창(그림·캐릭터로 복사), 캐릭터 → 출연진 가져오기
	import { _ } from "svelte-i18n";
	import { Pencil, UserPlus, UserRoundPlus } from "@lucide/svelte";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { Avatar, Badge, Button, Dialog, IconButton, ItemCard } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { toasts } from "$shared/stores/toast.svelte";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import { namesOf, splitPerson } from "$features/character/castLook";
	import { castStore } from "$features/character/castStore.svelte";
	import PhoneCharacterPickDialog from "$features/phone/PhoneCharacterPickDialog.svelte";
	import CastMemberItem from "./CastMemberItem.svelte";
	import { castFit } from "./cast.svelte";

	let { characterId, members, onchange }: { characterId: string; members: CastMember[]; onchange: () => void } = $props();
	const src = { source: "cast" };
	let picking = $state(false);
	let busy = $state<string | null>(null);
	/** 편집 창에 연 출연진 id */
	let editing = $state<string | null>(null);
	const edited = $derived(editing ? members.find((m) => m.id === editing) : undefined);

	$effect(() => {
		if (!library.images[characterId]) void library.loadImages(characterId);
	});
	/** 이 사람의 그림 (주인 캐릭터 에셋 중 `이름_감정`, 별칭 포함) */
	function assetsOf(m: CastMember) {
		const people = [[library.character(characterId)?.name ?? ""], namesOf(m)];
		return (library.images[characterId] ?? []).filter((a) => a.enabled && splitPerson(a.key, people)?.index === 1);
	}
	async function toCharacter(m: CastMember) {
		busy = m.id;
		try {
			const ch = await call(commands.copyCastToCharacter(m.id), src);
			await library.load();
			toasts.show({ tone: "success", message: $_("cast.copiedToCharacter", { values: { name: ch.name } }), action: { label: $_("cast.openCharacter"), run: () => nav.go({ page: "character", charId: ch.id }) } });
		} finally {
			busy = null;
		}
	}
	async function fromCharacter(id: string) {
		const m = await call(commands.copyCharacterToCast(id, characterId), src);
		await library.loadImages(characterId);
		castStore.forget();
		onchange();
		toasts.success($_("cast.copiedToCast", { values: { name: m.name } }));
	}
</script>

<div class="cast-tab">
	<div class="bar">
		<Button size="sm" variant="secondary" onclick={() => (picking = true)}>{#snippet icon()}<UserPlus />{/snippet}{$_("cast.fromCharacter")}</Button>
	</div>
	<!-- 캐릭터 목록과 같은 카드 (M50-6): 누르거나 연필을 누르면 편집 -->
	<div class="grid">
		{#each members as m (m.id)}
			{@const pics = assetsOf(m)}
			{@const fit = castFit(m.avatarFit)}
			<ItemCard
				title={m.name}
				desc={m.description || null}
				image={fileSrc(m.avatar)}
				ratio="3 / 4"
				imagePosition={m.avatar && fit ? `${fit.x ?? 50}% ${fit.y ?? 50}%` : undefined}
				onclick={() => (editing = m.id)}
			>
				{#snippet fallback()}
					<Avatar name={m.name} color={m.color} size={64} />
				{/snippet}
				{#snippet menu()}
					<IconButton size="sm" label={$_("common.edit")} onclick={() => (editing = m.id)}><Pencil /></IconButton>
					<IconButton size="sm" label={$_("cast.toCharacter")} disabled={busy === m.id} onclick={() => void toCharacter(m)}><UserRoundPlus /></IconButton>
				{/snippet}
				{#snippet badges()}
					{#if !m.enabled}<Badge>{$_("cast.offBadge")}</Badge>{/if}
					{#if pics.length}<Badge>{$_("cast.picsBadge", { values: { count: pics.length } })}</Badge>{/if}
				{/snippet}
			</ItemCard>
		{/each}
	</div>
</div>

{#if edited}
	<Dialog open title={edited.name} size="lg" onclose={() => (editing = null)}>
		<ul class="edit-one">
			<CastMemberItem member={edited} open ontoggle={() => (editing = null)} {onchange} />
		</ul>
		{#snippet footer()}
			<Button variant="secondary" disabled={busy === edited.id} onclick={() => void toCharacter(edited)}>{#snippet icon()}<UserRoundPlus />{/snippet}{$_("cast.toCharacter")}</Button>
			<Button onclick={() => (editing = null)}>{$_("common.close")}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if picking}
	<PhoneCharacterPickDialog title={$_("cast.fromCharacter")} exclude={[characterId]} onpick={(id) => void fromCharacter(id)} onclose={() => (picking = false)} />
{/if}

<style>
	.cast-tab {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.bar {
		display: flex;
		justify-content: flex-end;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(180px, 45%), 1fr));
		gap: var(--space-3);
	}
	.edit-one {
		margin: 0;
		padding: 0;
		list-style: none;
	}
</style>
