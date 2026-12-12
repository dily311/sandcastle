<script lang="ts">
	// 캐릭터 고르기: 대화방 폰 연락처 더하기, 캐릭터 → 출연진 복사 (M48-9)
	import { _ } from "svelte-i18n";
	import { Avatar, Dialog, Input } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { library } from "$features/character/library.svelte";
	import { isMultiBotChar } from "./phone.svelte";

	let { exclude, onpick, onclose, title }: { exclude: string[]; onpick: (id: string) => void; onclose: () => void; title?: string } = $props();

	let open = $state(true);
	let q = $state("");
	const list = $derived(
		library.characters.filter((c) => !exclude.includes(c.id) && !isMultiBotChar(c) && (!q.trim() || c.name.toLowerCase().includes(q.trim().toLowerCase()))),
	);
	function pick(id: string) {
		onpick(id);
		open = false;
		onclose();
	}
</script>

<Dialog bind:open title={title ?? $_("chatPhone.addCharacter")} size="sm" {onclose}>
	<Input bind:value={q} placeholder={$_("chatPhone.searchCharacter")} aria-label={$_("chatPhone.searchCharacter")} />
	<ul>
		{#each list as c (c.id)}
			<li>
				<button onclick={() => pick(c.id)}>
					<Avatar name={c.name} src={fileSrc(c.avatar)} fit={c.avatarFit ?? undefined} color={c.color || undefined} size={32} />
					<span>{c.name}</span>
				</button>
			</li>
		{:else}
			<li class="none">{$_("chatPhone.noCharacters")}</li>
		{/each}
	</ul>
</Dialog>

<style>
	ul {
		display: flex;
		flex-direction: column;
		max-height: 50vh;
		margin: var(--space-2) 0 0;
		padding: 0;
		list-style: none;
		overflow: auto;
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	button:hover {
		background: var(--surface-hover);
	}
	.none {
		padding: var(--space-2);
		color: var(--text-muted);
	}
</style>
