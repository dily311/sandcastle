<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ArrowRightLeft, X } from "@lucide/svelte";
	import { library, type Conversation } from "$features/character/library.svelte";
	import type { ChatSession } from "$features/character/session.svelte";
	import { changeScene, returnToChat } from "./changeScene";

	let { conv, session }: { conv: Conversation; session: ChatSession } = $props();
	let running = $state(false);
	const suggestion = $derived.by(() => {
		const offer = session.sceneOffer;
		if (!offer || session.busy || session.loading || session.convId !== conv.id) return;
		const to = library.conversation(offer.conversationId);
		if (!to) return;
		if (offer.action === "text") {
			if (conv.mode !== "chat" || to.mode !== "phone" || to.hostConversationId !== conv.id) return;
		} else if (offer.action === "meet" || offer.action === "back") {
			if (conv.mode !== "phone" || to.mode !== "chat" || conv.hostConversationId !== to.id) return;
		} else return;
		return { ...offer, to };
	});

	async function accept() {
		const current = suggestion;
		if (!current || running) return;
		const source = session;
		running = true;
		try {
			if (current.action === "back") returnToChat(current.to);
			else if (!await changeScene(conv, current.to)) return;
			source.dismissSceneOffer();
		} finally {
			running = false;
		}
	}
</script>

{#if suggestion}
	<div class="suggestion">
		<button class="accept" disabled={running} onclick={accept}>
			<ArrowRightLeft size={15} />
			<span>{$_("sceneSwitch.suggest")}</span>
			<strong>{$_(`sceneSwitch.${suggestion.action}`)}</strong>
		</button>
		<button aria-label={$_("sceneSwitch.dismiss")} title={$_("sceneSwitch.dismiss")} disabled={running} onclick={() => session.dismissSceneOffer()}><X size={16} /></button>
	</div>
{/if}

<style>
	.suggestion {
		display: flex;
		align-items: center;
		align-self: center;
		max-width: 100%;
		margin: var(--space-1) auto;
		background: var(--surface-2);
		border: 1px solid var(--border);
		border-radius: 18px;
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2);
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.accept {
		padding-inline-start: var(--space-3);
		flex-wrap: wrap;
	}
	strong, button:hover { color: var(--accent); }
</style>
