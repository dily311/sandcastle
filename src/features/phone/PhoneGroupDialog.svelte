<script lang="ts">
	// 채팅방 추가·초대 (M68·M69): 나와 대화 상대를 고른다. 개인·단체 채팅방은 같은 방 (멤버 수만 다름).
	// 새로 만들 때 나 + 한 사람 = 1:1 대화. 나를 빼면 멤버끼리 대화하고 나는 지켜보기만 (둘 이상 필요)
	import { _ } from "svelte-i18n";
	import { Avatar, Button, Dialog, Input } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { Check } from "@lucide/svelte";
	import type { GroupMember, Look } from "./chatPhone.svelte";

	let {
		candidates,
		me,
		initial = [],
		initialWithOwner = true,
		editing = false,
		onsave,
		onclose,
	}: {
		candidates: Look[];
		/** 폰 주인 (빼면 지켜보기 방) */
		me: Look | null | undefined;
		initial?: GroupMember[];
		initialWithOwner?: boolean;
		/** 이미 있는 채팅방(개인·단체)의 멤버 바꾸기 (이름 칸 없음) */
		editing?: boolean;
		onsave: (title: string, members: GroupMember[], withOwner: boolean) => Promise<unknown> | unknown;
		onclose: () => void;
	} = $props();

	let open = $state(true);
	let title = $state("");
	let q = $state("");
	let busy = $state(false);
	// svelte-ignore state_referenced_locally
	let picked = $state<string[]>(initial.map((m) => `${m.kind}:${m.id}`));
	// svelte-ignore state_referenced_locally
	let withMe = $state(initialWithOwner);
	const people = $derived(candidates.filter((c) => c.kind !== "group"));
	const shown = $derived(q.trim() ? people.filter((c) => c.name.toLowerCase().includes(q.trim().toLowerCase())) : people);
	const key = (c: Look) => `${c.kind}:${c.id}`;
	/** 1:1 대화가 되는가 (만들 때만) */
	const single = $derived(!editing && withMe && picked.length === 1);
	const ok = $derived(withMe ? picked.length >= 1 : picked.length >= 2);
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
			await onsave(title.trim(), members, withMe);
			open = false;
			onclose();
		} finally {
			busy = false;
		}
	}
</script>

<Dialog bind:open title={editing ? $_("phoneUi.groupEditTitle") : $_("phoneUi.groupNewTitle")} size="sm" {onclose}>
	{#if !editing && !single && picked.length >= 2}
		<Input bind:value={title} placeholder={$_("phoneUi.groupNamePlaceholder")} aria-label={$_("phoneUi.groupNameAria")} />
	{/if}
	{#if people.length > 6}
		<Input bind:value={q} placeholder={$_("phoneUi.searchFriendPlaceholder")} aria-label={$_("phoneUi.searchFriendAria")} />
	{/if}
	<p class="count">{withMe ? $_("phoneUi.groupPicked", { values: { count: picked.length } }) : $_("phoneUi.groupWatchHint")}</p>
	<ul>
		{#if me}
			<li class="me">
				<button type="button" role="checkbox" aria-checked={withMe} class:on={withMe} onclick={() => (withMe = !withMe)}>
					<Avatar name={me.name} src={fileSrc(me.avatar)} fit={me.avatarFit ?? undefined} color={me.color ?? undefined} size={32} />
					<span class="name">{me.name} <small>{$_("phoneUi.groupMe")}</small></span>
					<span class="tick">{#if withMe}<Check />{/if}</span>
				</button>
			</li>
		{/if}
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
		<Button variant="primary" disabled={!ok || busy} onclick={() => void save()}>{editing ? $_("common.save") : single ? $_("phoneUi.groupStart") : $_("phoneUi.groupCreate")}</Button>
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
	.me {
		margin-bottom: var(--space-1);
		padding-bottom: var(--space-1);
		border-bottom: 1px solid var(--border);
	}
	small {
		color: var(--text-muted);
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
