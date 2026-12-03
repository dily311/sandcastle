<script lang="ts">
	// 대화를 다른 캐릭터로 옮기기 (5-O-3, ADR-041 ③): 옮기기만 — 지난 메시지 이름은 그대로, 폴더는 비우고 폰 연결은 풂
	import { _ } from "svelte-i18n";
	import { Button, Dialog, ProfilePicker, type ProfileOption } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { nav } from "$app/nav.svelte";
	import { library, type Conversation } from "./library.svelte";

	let { conv = $bindable(null) }: { conv: Conversation | null } = $props();
	let target = $state<string | null>(null);
	let busy = $state(false);
	const options = $derived<ProfileOption[]>(
		library.characters
			.filter((c) => c.id !== conv?.characterId)
			.map((c) => ({ id: c.id, name: c.name, display: null, avatar: c.avatar, avatarFit: c.avatarFit, color: c.color, description: c.description })),
	);
	$effect(() => {
		if (conv) target = null;
	});
	async function move() {
		const c = conv;
		if (!c || !target || busy) return;
		busy = true;
		try {
			await call(commands.reassignConversationsCharacter([c.id], target), { source: "chat" });
			await library.load();
			const to = target;
			conv = null;
			toasts.success($_("chatExtra.moveConv.done", { values: { name: library.character(to)?.name ?? "" } }));
			void nav.go({ page: "character", charId: to, convId: c.id });
		} finally {
			busy = false;
		}
	}
</script>

<Dialog open={!!conv} title={$_("chatExtra.moveConv.title")} onclose={() => (conv = null)}>
	<div class="body">
		<ProfilePicker label={$_("chatExtra.moveConv.pick")} {options} value={target} onchange={(id) => (target = id)} />
		<p class="hint">{$_("chatExtra.moveConv.hint")}</p>
	</div>
	{#snippet footer()}
		<Button variant="ghost" onclick={() => (conv = null)}>{$_("common.cancel")}</Button>
		<Button disabled={!target} loading={busy} onclick={move}>{$_("chatExtra.moveConv.confirm")}</Button>
	{/snippet}
</Dialog>

<style>
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
</style>
