<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Select from "$/ui/Select.svelte";
	import type { Player } from "./player.svelte";
	import { createValues } from "./values.svelte";

	/** Hands something over to someone who is there. The story tells it, and nobody is asked to answer yet. */
	let { story, timeline, player, onclose }: { story: Story; timeline: Timeline; player: Player; onclose: () => void } = $props();
	const app = useApp();
	const values = createValues(app, () => story, () => app.changes);
	const here = $derived(app.hereOf(story.id).flatMap(id => app.person(id) ?? []));
	const bags = $derived(values.bags.filter(bag => bag.items.length));
	let picked = $state.raw<{ key: string; item: string } | null>(null);
	let to = $state<string | null>(null);
	let giving = $state(false);
	const recipient = $derived(here.find(p => p.id === to) ?? here[0]);
	/** One act of giving, however often it has to be sent. */
	const acts = new Map<string, string>();

	async function give() {
		if (!picked || !recipient || giving) return;
		giving = true;
		const key = JSON.stringify([picked.key, picked.item, recipient.id]);
		if (!acts.has(key)) acts.set(key, crypto.randomUUID());
		try {
			await app.commands.storyGiveItemV1({
				...app.fence(),
				storyId: story.id,
				logicalActionId: acts.get(key)!,
				itemKey: picked.key,
				item: picked.item,
				recipientId: recipient.id,
				audienceIds: [...new Set([story.personaId, ...here.map(p => p.id)].filter(id => id !== null))],
				body: t("game.gave", { name: recipient.name, item: picked.item }),
				place: player.place,
			});
			app.touch();
			await timeline.refresh();
			player.toEnd();
			onclose();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			giving = false;
		}
	}
</script>

<Dialog title={t("game.gift")} {onclose}>
	{#if bags.length && recipient}
		{#each bags as bag (bag.key)}
			<div class="bag" role="radiogroup" aria-label={bag.key}>
				{#each bag.items as item, i (i)}<button type="button" role="radio" class="sc-press sc-edge" aria-checked={picked?.key === bag.key && picked.item === item} onclick={() => (picked = { key: bag.key, item })}>{item}</button>{/each}
			</div>
		{/each}
		{#if here.length > 1}<Select label={t("game.giveTo")} value={recipient.id} options={here.map(p => ({ value: p.id, label: p.name }))} onchange={id => (to = id)} />{/if}
		<div class="end"><Button look="primary" disabled={!picked || giving} onclick={give}>{t("game.give", { name: recipient.name })}</Button></div>
	{:else}
		<p>{t("game.emptyBag")}</p>
	{/if}
</Dialog>

<style>
	.bag {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	button[role="radio"] {
		min-height: var(--height-button);
		padding: 0 var(--space-16);
		border-radius: var(--radius-control);
	}
	button[aria-checked="true"] {
		--press-rest: var(--color-selected);
		--press-ink: var(--color-on-selected);
	}
	.end {
		display: flex;
		justify-content: flex-end;
	}
	p {
		margin: 0;
		color: var(--color-text-soft);
	}
</style>
