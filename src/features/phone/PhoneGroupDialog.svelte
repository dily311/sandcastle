<script lang="ts">
	// 단체 채팅방 만들기·초대 (M68): 방 이름(만들 때)과 초대할 친구를 고른다. 둘 이상이어야 방이 됨
	import { _ } from "svelte-i18n";
	import { Avatar, Button, Dialog, Input } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { Check } from "@lucide/svelte";
	import type { GroupMember, Look } from "./chatPhone.svelte";

	let {
		candidates,
		initial = [],
		editing = false,
		onsave,
		onclose,
	}: {
		candidates: Look[];
		initial?: GroupMember[];
		/** 이미 있는 방의 멤버 바꾸기 (이름 칸 없음) */
		editing?: boolean;
		onsave: (title: string, members: GroupMember[]) => Promise<unknown> | unknown;
		onclose: () => void;
	} = $props();

	let open = $state(true);
	let title = $state("");
	let q = $state("");
	let busy = $state(false);
	// svelte-ignore state_referenced_locally
	let picked = $state<string[]>(initial.map((m) => `${m.kind}:${m.id}`));
	const people = $derived(candidates.filter((c) => c.kind === "character" || c.kind === "cast"));
	const shown = $derived(q.trim() ? people.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase())) : people);
	const key = (c: Look) => `${c.kind}:${c.id}`;
	function toggle(c: Look) {
		const k = key(c);
		picked = picked.includes(k) ? picked.filter((x) => x !== k) : [...picked, k];
	}
	async function save() {
		const members = picked
			.map((k) => people.find((c) => key(c) === k))
			.filter((c) => !!c)
			.map((c) => ({ kind: c.kind as GroupMember["kind"], id: c.id }));
		busy = true;
		try {
			await onsave(title.trim(), members);
			open = false;
			onclose();
		} finally {
			busy = false;
		}
	}
</script>

<Dialog bind:open title={editing ? $_("phoneUi.groupEditTitle") : $_("phoneUi.groupNewTitle")} size="sm" {onclose}>
	{#if !editing}
		<Input bind:value={title} placeholder={$_("phoneUi.groupNamePlaceholder")} aria-label={$_("phoneUi.groupNameAria")} />
	{/if}
	{#if people.length > 6}
		<Input bind:value={q} placeholder={$_("phoneUi.searchFriendPlaceholder")} aria-label={$_("phoneUi.searchFriendAria")} />
	{/if}
	<p class="count">{$_("phoneUi.groupPicked", { values: { count: picked.length } })}</p>
	<ul>
		{#each shown as c (key(c))}
			{@const on = picked.includes(key(c))}
			<li>
				<button type="button" role="checkbox" aria-checked={on} class:on onclick={() => toggle(c)}>
					<Avatar name={c.name} src={fileSrc(c.avatar)} fit={c.avatarFit ?? undefined} color={c.color ?? undefined} size={32} />
					<span class="name">{c.name}</span>
					<span class="tick">{#if on}<Check />{/if}</span>
				</button>
			</li>
		{:else}
			<li class="none">{$_("phoneUi.groupNoFriends")}</li>
		{/each}
	</ul>
	{#snippet footer()}
		<Button onclick={() => ((open = false), onclose())}>{$_("common.cancel")}</Button>
		<Button variant="primary" disabled={picked.length < 2 || busy} onclick={() => void save()}>{editing ? $_("common.save") : $_("phoneUi.groupCreate")}</Button>
	{/snippet}
</Dialog>

<style>
	.count {
		margin: var(--space-2) 0 0;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	ul {
		display: flex;
		flex-direction: column;
		max-height: 50vh;
		margin: var(--space-1) 0 0;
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
	.name {
		flex: 1;
		min-width: 0;
	}
	.tick {
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		border: 1.5px solid var(--border-strong, var(--border));
		border-radius: 50%;
	}
	.on .tick {
		border-color: var(--accent);
		background: var(--accent);
		color: var(--accent-contrast, #fff);
	}
	.tick :global(svg) {
		width: 14px;
		height: 14px;
	}
	.none {
		padding: var(--space-2);
		color: var(--text-muted);
	}
</style>
