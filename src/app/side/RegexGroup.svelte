<script lang="ts">
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";
	import RegexBridgeDialog from "./RegexBridgeDialog.svelte";
	import RegexDialog from "./RegexDialog.svelte";
	import OriginalImport from "./OriginalImport.svelte";
	import { regroup, scriptsOf, type Row, type Script } from "./regexes";

	let { name, items, onpreset }: { name: string; items: Item[]; onpreset?: (scripts: Script[]) => void } = $props();
	const app = useApp();
	const saved = $derived(items.flatMap(item => scriptsOf(item).map(script => ({ item, script }))));
	/** The order while something is being dragged. */
	let moving = $state.raw<Row[] | null>(null);
	const rows = $derived(moving ?? saved);
	const active = $derived(rows.filter(r => r.item.enabled && !r.script.disabled).length);
	const sorting = createSorting(
		(from, to) => (moving = moved(rows, from, to)),
		async () => {
			if (moving) await store(moving);
			moving = null;
		},
	);
	// Keep quarantined rules when the last active rule is deleted individually.
	function hasUnlistedOriginal(item: Item) {
		try {
			const raw = JSON.parse(item.rawJson);
			const original = raw?.regexScripts ?? raw?.regex_scripts ?? raw;
			return (Array.isArray(original) ? original.length : 1) > scriptsOf(item).length;
		} catch {
			return false;
		}
	}
	async function store(next: Row[]) {
		for (const { item, scripts } of regroup(items, next)) {
			if (item.kind === "preset") {
				if (onpreset) onpreset(scripts);
				else await app.library.save(item, { dataJson: JSON.stringify({ ...JSON.parse(item.dataJson), regexScripts: scripts, regexEnabled: scripts.length > 0 }) });
			} else if (scripts.length || hasUnlistedOriginal(item)) await app.library.save(item, { dataJson: JSON.stringify(scripts) });
			else await app.library.remove(item.id);
		}
	}
	let editing = $state.raw<Row | null>(null);
	let converting = $state.raw<{ itemId: string; scriptIndex: number } | null>(null);
	const indexOf = (row: Row) => {
		let count = 0;
		for (const candidate of saved) {
			if (candidate === row) return count;
			if (candidate.item.id === row.item.id) count++;
		}
		return 0;
	};
	const change = (row: Row, patch: Partial<Script>) => store(rows.map(r => (r === row ? { item: r.item, script: { ...r.script, ...patch } } : r)));
</script>

{#snippet rules()}
	<ul {@attach sorting.list}>
		{#each rows as row, i (i)}
			<li class:held={sorting.held === i}>
				<button type="button" class="grip" data-grip aria-label={t("side.reorder", { name: row.script.scriptName })} {...sorting.grip(i)}><Icon name="grip" small /></button>
				<span class="name" class:off={row.script.disabled || !row.item.enabled} title={row.script.findRegex}>{row.script.scriptName || row.item.name}</span>
				{#if row.item.kind === "regex"}
					<IconButton icon="status" label={t("regexBridge.convert")} disabled={moving !== null || sorting.held !== null} onclick={() => (converting = { itemId: row.item.id, scriptIndex: indexOf(row) })} />
				{/if}
				<IconButton icon="edit" label={t("side.edit", { name: row.script.scriptName })} onclick={() => (editing = row)} />
				<IconButton icon="trash" label={t("side.delete", { name: row.script.scriptName })} onclick={() => store(rows.filter(r => r !== row))} />
				<Switch label={t("side.use", { name: row.script.scriptName })} checked={row.item.enabled && !row.script.disabled} onchange={on => change(row, { disabled: !on })} />
			</li>
		{/each}
	</ul>
{/snippet}

{#if onpreset}
	{@render rules()}
{:else}
	<details open>
		<summary>
			<span class="caret"><Icon name="forward" small /></span><b>{name}</b><small>{active}/{rows.length}</small>
			{#each items.filter(item => item.kind === "regex" && item.rawJson !== item.dataJson) as item (item.id)}
				<OriginalImport raw={item.rawJson} name={item.name} />
			{/each}
		</summary>
		{@render rules()}
	</details>
{/if}
{#if editing}
	{@const row = editing}
	<RegexDialog script={row.script} onsave={script => change(row, script)} onconvert={row.item.kind === "preset" ? undefined : () => (converting = { itemId: row.item.id, scriptIndex: indexOf(row) })} onclose={() => (editing = null)} />
{/if}
{#if converting}
	<RegexBridgeDialog itemId={converting.itemId} scriptIndex={converting.scriptIndex} onclose={() => (converting = null)} />
{/if}

<style>
	details {
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-6);
		flex-wrap: wrap;
		padding: var(--space-4) var(--space-8);
		background: var(--color-selected);
		color: var(--color-on-selected);
		font: var(--text-caption);
		list-style: none;
		cursor: pointer;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	b {
		flex: 1;
	}
	small {
		color: var(--color-text-soft);
		font-variant-numeric: tabular-nums;
	}
	.caret {
		display: inline-flex;
	}
	details[open] .caret {
		transform: rotate(90deg);
	}
	ul {
		margin: 0;
		padding: var(--space-4);
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding-right: var(--space-4);
		border-radius: var(--radius-small);
	}
	li:hover,
	.held {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font: var(--text-body);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.off {
		color: var(--color-text-soft);
	}
	ul li .grip {
		display: grid;
		place-items: center;
		width: var(--space-24);
		padding: 0;
		border: 0;
		background: transparent;
		color: var(--color-text-soft);
		cursor: grab;
		touch-action: none;
	}
	summary small {
		color: inherit;
	}
</style>
