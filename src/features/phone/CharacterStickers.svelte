<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Gift } from "@lucide/svelte";
	import { Button, Dialog, Spinner, Switch } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { stickers } from "./stickers.svelte";
	import { library } from "$features/character/library.svelte";
	import { call, commands } from "$shared/ipc/client";
	import type { ChatSession } from "$features/character/session.svelte";

	let { session, name, sender, onclose }: {
		session: ChatSession;
		name: string;
		sender: { name: string; id: string; kind: string } | null;
		onclose: () => void;
	} = $props();
	const meta = $derived((library.conversation(session.convId)?.meta ?? {}) as {
		phoneStickerPacks?: string[];
		phoneCharacterStickerPacks?: string[];
	});
	const assigned = $derived(meta.phoneCharacterStickerPacks);
	const enabled = $derived(assigned ?? meta.phoneStickerPacks ?? stickers.packs.map((p) => p.name));
	let busy = $state(true);
	let gifted = $state<string[]>([]);
	onMount(() => { void stickers.load().finally(() => (busy = false)); });

	async function change(next: string[] | null, gift?: string) {
		if (busy || session.busy) return;
		busy = true;
		try {
			const convId = session.convId;
			await library.patchMeta(convId, { phoneCharacterStickerPacks: next });
			if (!gift) return;
			const saved = await call(commands.appendMessage({
				conversationId: convId,
				seq: (session.last?.seq ?? 0) + 1,
				role: "user",
				name: sender?.name ?? null,
				characterId: null,
				content: $_("characterStickers.sent", { values: { pack: gift } }),
				meta: { sender: { ...sender, type: "user" }, stickerGift: gift },
			}), { source: "phone" });
			session.messages = [...session.messages, saved];
			gifted = [...gifted, gift];
			await library.refresh(convId);
		} finally {
			busy = false;
		}
	}
</script>

<Dialog open title={$_("characterStickers.title")} {onclose} size="md">
	<p>{$_("characterStickers.desc", { values: { name } })}</p>
	{#if !stickers.loaded}
		<Spinner />
	{:else if stickers.packs.length}
		<div class="row">
			<span>{$_("characterStickers.follow")}</span>
			<Switch label={$_("characterStickers.follow")} hideLabel checked={assigned == null} disabled={busy || session.busy} onchange={(v) => change(v ? null : [...enabled])} />
		</div>
		{#each stickers.packs as pack (pack.name)}
			{@const checked = enabled.includes(pack.name)}
			<div class="row">
				{#if pack.cover}<img src={fileSrc(pack.cover)} alt="" loading="lazy" />{/if}
				<span>{pack.name} <small>({pack.count})</small></span>
				<Switch label={pack.name} hideLabel checked={checked} disabled={busy || session.busy} onchange={(v) => change(v ? [...enabled, pack.name] : enabled.filter((p) => p !== pack.name))} />
				<Button size="sm" variant="secondary" disabled={busy || session.busy || gifted.includes(pack.name)} onclick={() => change([pack.name, ...enabled.filter((p) => p !== pack.name)], pack.name)}>
					{#snippet icon()}<Gift />{/snippet}
					{gifted.includes(pack.name) ? $_("characterStickers.done") : $_("characterStickers.gift")}
				</Button>
			</div>
		{/each}
	{:else}
		<p>{$_("characterStickers.empty")}</p>
	{/if}
</Dialog>

<style>
	p { font-size:var(--text-sm); color:var(--text-muted); line-height:1.6; }
	.row { display:flex; align-items:center; gap:var(--space-3); padding:var(--space-3) 0; border-top:1px solid var(--border); }
	span { flex:1; min-width:0; overflow-wrap:anywhere; }
	img { width:40px; height:40px; object-fit:contain; }
</style>
