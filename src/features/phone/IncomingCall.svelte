<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Phone, PhoneOff } from "@lucide/svelte";
	import { nav } from "$app/nav.svelte";
	import { Avatar } from "$shared/ui";
	import { onEvent } from "$shared/ipc/events";
	import { fileSrc } from "$shared/ipc/file";
	import { library } from "$features/character/library.svelte";
	import { roomLook } from "./chatPhone.svelte";
	import { incoming, type Invitation } from "./incoming.svelte";

	const invite = $derived(incoming.ringing);
	const conv = $derived(invite ? library.conversation(invite.conversationId) : undefined);
	const caller = $derived(conv ? roomLook(conv) : undefined);

	onMount(() => {
		const off = onEvent<Invitation>("phone:incoming-call", (event) => {
			if (document.visibilityState === "visible") incoming.offer(event);
		});
		return () => {
			void off.then(stop => stop());
			incoming.ringing = incoming.accepted = null;
		};
	});

	$effect(() => {
		const request = incoming.ringing ?? incoming.accepted;
		if (!request) return;
		const timer = setTimeout(() => incoming.dismiss(request.callId), Math.max(0, request.expiresAt - Date.now()));
		return () => clearTimeout(timer);
	});

	async function answer(request: Invitation) {
		await nav.go({ page: "phone", app: "messages", convId: request.conversationId });
		const route = nav.current;
		if (route.page === "phone" && route.convId === request.conversationId) incoming.accept(request.callId);
	}
</script>

{#if invite && caller && !incoming.active}
	{@const request = invite}
	<section class="ring" aria-label={$_("phoneCall.incoming")} aria-live="polite">
		<Avatar name={caller.name} src={fileSrc(caller.avatar)} size={44} />
		<div>
			<strong>{caller.name}</strong>
			<small>{$_("phoneCall.ringing")}</small>
		</div>
		<button class="reject" aria-label={$_("phoneCall.reject")} title={$_("phoneCall.reject")} onclick={() => incoming.dismiss(request.callId)}><PhoneOff /></button>
		<button class="accept" aria-label={$_("phoneCall.answer")} title={$_("phoneCall.answer")} onclick={() => void answer(request)}><Phone /></button>
	</section>
{/if}

<style>
	.ring {
		position: fixed;
		z-index: 1200;
		top: calc(env(safe-area-inset-top, 0px) + 48px);
		inset-inline: 0;
		margin: auto;
		box-sizing: border-box;
		width: min(400px, calc(100% - 24px));
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 14px;
		background: var(--surface-solid, var(--surface));
		color: var(--text);
		border-radius: 20px;
		border: 1px solid var(--border);
		box-shadow: 0 8px 30px #0003;
	}
	div { flex: 1; min-width: 0; }
	strong { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
	small { display: block; color: var(--text-muted); margin-top: 3px; }
	button { display: grid; place-items: center; width: 44px; height: 44px; border: 0; border-radius: 50%; color: white; cursor: pointer; }
	.reject { background: #c9384b; }
	.accept { background: #138454; }
</style>
