<script lang="ts">
	// AI가 제안한 넘어가기 (5-M-6-3, ADR-034 추가 5-M-6): 응답 끝 태그를 앱이 떼어 meta.info.switchOffer에 둔 것.
	// 누르면 짝 대화로 넘어간다(요약 한 번 — 누를 때만).
	import { _ } from "svelte-i18n";
	import { Footprints, Smartphone } from "@lucide/svelte";
	import { Button } from "$shared/ui";
	import { library } from "$features/character/library.svelte";
	import { switchSides } from "./switch.svelte";

	let { convId }: { convId: string } = $props();
	const conv = $derived(library.conversation(convId));
	let busy = $state(false);
	async function go() {
		if (!conv || busy) return;
		busy = true;
		try {
			await switchSides(conv, { offered: true });
		} finally {
			busy = false;
		}
	}
</script>

{#if conv}
	<div class="switch-offer sc-switch-offer">
		<Button size="sm" variant="secondary" loading={busy} onclick={go}>
			{#snippet icon()}{#if conv.mode === "phone"}<Footprints />{:else}<Smartphone />{/if}{/snippet}
			{$_(conv.mode === "phone" ? "phoneSwitch.toChat" : "phoneSwitch.toPhone")}
		</Button>
	</div>
{/if}

<style>
	.switch-offer {
		display: flex;
		margin-top: var(--space-1);
	}
</style>
