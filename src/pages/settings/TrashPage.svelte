<script lang="ts">
	import type { TrashItemV1 as Thing } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import { ago } from "$/ui/time";
	import Group from "./Group.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const { commands } = app;
	let things = $state.raw<Thing[]>([]);
	let loaded = $state(false);
	/** What is about to be gone for good. Null for everything. */
	let purging = $state.raw<{ only: Thing | null } | null>(null);
	/** Who could see what when the list shown was read. Acting on the list is held to it. */
	let listFence: ReturnType<typeof app.sealed> | null = null;

	async function load() {
		try {
			const seen = app.sealed();
			things = (await commands.trashListV1(null)).toSorted((a, b) => Number(BigInt(b.deletedAtMs) - BigInt(a.deletedAtMs)));
			listFence = seen;
			loaded = true;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	$effect(() => void load());
	function listed() {
		if (!listFence) throw new Error("STALE_VISIBILITY_EPOCH");
		return listFence;
	}
	async function restore(thing: Thing) {
		try {
			const seen = listed();
			await commands.trashRestoreV1(thing.entityKind, thing.id, seen.expectedVisibilityEpoch, seen.expectedRestoreGeneration);
			await app.load();
		} catch (error) {
			showError(t("trash.restoreFailed"), error);
		}
		await load();
	}
	async function purge() {
		const { only } = purging!;
		purging = null;
		try {
			const seen = listed();
			await commands.trashPurgeV1(
				only ? { scope: "items", items: [{ entityKind: only.entityKind, id: only.id }] } : { scope: "all" },
				seen.expectedVisibilityEpoch,
				seen.expectedRestoreGeneration,
			);
		} catch (error) {
			showError(t("error.delete"), error);
		}
		await load();
	}
</script>

<Section title={t("trash.title")}>
	{#snippet actions()}{#if things.length}<Button look="danger" onclick={() => (purging = { only: null })}>{t("trash.purgeAll")}</Button>{/if}{/snippet}
	<Group>
		{#each things as thing (`${thing.entityKind}:${thing.id}`)}
			<div class="thing">
				<div><b>{thing.label}</b><small>{t(`trash.${thing.entityKind}`)} · {ago(Number(thing.deletedAtMs), language())}</small></div>
				<IconButton icon="undo" label={t("trash.restore", { name: thing.label })} onclick={() => restore(thing)} />
				<IconButton icon="trash" label={t("trash.purge", { name: thing.label })} onclick={() => (purging = { only: thing })} />
			</div>
		{:else}
			{#if loaded}<p>{t("trash.empty")}</p>{/if}
		{/each}
	</Group>
</Section>

{#if purging}
	<Dialog title={t("trash.purgeTitle")} onclose={() => (purging = null)}>
		<p>{purging.only ? t("trash.purgeOne", { name: purging.only.label }) : t("trash.purgeBody", { count: String(things.length) })}</p>
		<div class="confirm"><Button onclick={() => (purging = null)}>{t("common.cancel")}</Button><Button look="danger" onclick={purge}>{t("stories.deleteConfirm")}</Button></div>
	</Dialog>
{/if}

<style>
	.thing {
		display: flex;
		align-items: center;
		min-height: var(--height-setting);
	}
	.thing > div {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
	}
	b {
		overflow: hidden;
		font: var(--text-body-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small,
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	p {
		padding: var(--space-12) 0;
	}
	.confirm {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
