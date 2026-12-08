<script lang="ts">
	// 캐릭터 페이지 "출연진" 탭 (M48-9): 다인봇 출연진의 그림(프사·에셋)과 출연진 ↔ 캐릭터 복사
	import { _ } from "svelte-i18n";
	import { UserPlus, UserRoundPlus } from "@lucide/svelte";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { Avatar, Button, IconButton } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { toasts } from "$shared/stores/toast.svelte";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import { namesOf, splitPerson } from "$features/character/castLook";
	import { castStore } from "$features/character/castStore.svelte";
	import PhoneCharacterPickDialog from "$features/phone/PhoneCharacterPickDialog.svelte";
	import { castFit } from "./cast.svelte";

	let { characterId, members, onchange }: { characterId: string; members: CastMember[]; onchange: () => void } = $props();
	const src = { source: "cast" };
	let picking = $state(false);
	let busy = $state<string | null>(null);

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
	<ul class="cards">
		{#each members as m (m.id)}
			{@const pics = assetsOf(m)}
			<li class:off={!m.enabled}>
				<div class="head">
					<Avatar name={m.name} src={fileSrc(m.avatar)} fit={castFit(m.avatarFit)} color={m.color} size={48} />
					<span class="who"><b>{m.name}</b><small>{m.description || $_("cast.summaryNoDesc")}</small></span>
					<IconButton size="sm" label={$_("cast.toCharacter")} disabled={busy === m.id} onclick={() => void toCharacter(m)}><UserRoundPlus /></IconButton>
				</div>
				{#if pics.length}
					<div class="pics">
						{#each pics as a (a.id)}
							<figure title={a.key}><img src={imageSrc(a)} alt={a.key} loading="lazy" /><figcaption>{splitPerson(a.key, [[library.character(characterId)?.name ?? ""], namesOf(m)])?.emotion || $_("cast.emotionDefault")}</figcaption></figure>
						{/each}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
</div>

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
	.cards {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.cards li {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.cards li.off {
		opacity: 0.6;
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-3);
	}
	.who {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	.who small {
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-xs);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.pics {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	figure {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 2px;
		width: 64px;
		margin: 0;
	}
	figure img {
		width: 64px;
		height: 64px;
		border-radius: var(--radius-sm);
		object-fit: cover;
	}
	figcaption {
		max-width: 100%;
		overflow: hidden;
		color: var(--text-muted);
		font-size: var(--text-xs);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
