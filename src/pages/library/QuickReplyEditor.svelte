<script lang="ts">
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { quickSetOf } from "$/app/slash/commands";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import Switch from "$/ui/Switch.svelte";

	let { item }: { item: Item } = $props();
	const { library } = useApp();
	const start = untrack(() => quickSetOf(item.dataJson));
	let entries = $state(start.entries.map((entry, key) => ({ key, ...entry })));
	let autoSend = $state(start.autoSend);
	let next = start.entries.length;
	const written = $derived(JSON.stringify({ name: item.name, entries: entries.map(({ key: _, ...entry }) => entry), autoSend }));
	const sorting = createSorting(
		(from, to) => (entries = moved(entries, from, to)),
		() => {},
	);
	autosave(
		() => written,
		() => void (written !== library.get(item.id)?.dataJson && library.save(item, { dataJson: written })),
	);
</script>

<p>{t("library.quick_replyHelp")}</p>
<div class="send"><div><b>{t("quick.send")}</b><p>{t("quick.sendHelp")}</p></div><Switch label={t("quick.send")} checked={autoSend} onchange={on => (autoSend = on)} /></div>
<ul {@attach sorting.list}>
	{#each entries as entry, i (entry.key)}
		{@const n = String(i + 1)}
		<li class:held={sorting.held === i}>
			<button type="button" class="grip" data-grip aria-label={t("side.reorder", { name: entry.label || n })} {...sorting.grip(i)}><Icon name="grip" small /></button>
			<div>
				<input aria-label={t("quick.label", { n })} placeholder={t("quick.labelHint")} maxlength="60" bind:value={entry.label} />
				<textarea rows="2" aria-label={t("quick.message", { n })} placeholder={t("quick.messageHint")} spellcheck="false" bind:value={entry.message}></textarea>
			</div>
			<IconButton icon="close" label={t("side.delete", { name: entry.label || n })} onclick={() => (entries = entries.filter(e => e !== entry))} />
		</li>
	{/each}
</ul>
<div><Button onclick={() => entries.push({ key: next++, label: "", message: "", title: "" })}><Icon name="plus" small />{t("quick.add")}</Button></div>

<style>
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.send {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		align-items: flex-start;
		gap: var(--space-1);
		padding: var(--space-2);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	.held {
		opacity: 0.6;
	}
	.grip {
		padding: var(--space-2) var(--space-1);
		border: 0;
		background: none;
		color: var(--text-secondary);
		cursor: grab;
		touch-action: none;
	}
	li div {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-1);
		min-width: 0;
	}
	input,
	textarea {
		width: 100%;
		padding: 0.375rem var(--space-3);
		border: 0;
		border-radius: 0.375rem;
		background: var(--bg-main);
		font-size: var(--fs-secondary);
	}
	textarea {
		max-height: 50vh;
		resize: vertical;
		field-sizing: content;
	}
</style>
