<script lang="ts">
	import Badge from "$/ui/Badge.svelte";
	import { untrack } from "svelte";
	import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { autosave } from "$/ui/autosave.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Group from "$/pages/settings/Group.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Select from "$/ui/Select.svelte";
	import Slider from "$/ui/Slider.svelte";
	import { createSorting, moved } from "$/ui/sorting.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { useApp } from "../state.svelte";
	import RegexGroup from "./RegexGroup.svelte";
	import RegexDialog from "./RegexDialog.svelte";
	import OriginalImport from "./OriginalImport.svelte";
	import { blank, scriptsOf } from "./regexes";
	import PresetPrompts from "./PresetPrompts.svelte";
	import { atTimes, freshBlock, isHistory, readOverrides, readPreset, times, timesOf, writePreset } from "./presets";

	/** Changes save themselves once typing stops. */
	let { preset }: { preset: Item } = $props();
	const { library } = useApp();
	const start = untrack(() => readPreset(preset.dataJson));
	let options = $state(start.options);
	let blocks = $state(start.blocks.map((block, key) => ({ key, block })));
	let overrides = $state(untrack(() => readOverrides(preset.dataJson)));
	const initialRegex = untrack(() => scriptsOf(preset));
	let regex = $state.raw(initialRegex);
	let adding = $state(false);
	const regexItem = $derived({ ...preset, dataJson: JSON.stringify({ regexScripts: regex }) });
	let next = start.blocks.length;
	let open = $state<number | null>(null);
	const written = $derived(writePreset(untrack(() => preset.dataJson), blocks.map(b => b.block), options, overrides, regex === initialRegex ? undefined : regex));
	let last = untrack(() => written);
	const sorting = createSorting(
		(from, to) => (blocks = moved(blocks, from, to)),
		() => {},
	);

	async function save() {
		if (written === last) return;
		last = written;
		if (!(await library.save(preset, { dataJson: written }))) last = "";
	}
	autosave(() => written, save);

	function add() {
		open = next;
		blocks.push({ key: next++, block: freshBlock(t("preset.newBlock")) });
	}
</script>

<div class="editor">
	<Group title={t("preset.options")}>
		<div class="options">
			<Slider label={t("preset.maxTokens")} help={t("preset.maxTokensHelp")} bind:value={options.maxTokens} min={64} max={32768} step={64} rest={1024} />
			<Slider label={t("preset.temperature")} help={t("preset.temperatureHelp")} bind:value={options.temperature} min={0} max={2} step={0.05} rest={1} />
			<Slider label="Top P" help={t("preset.topPHelp")} bind:value={options.topP} min={0} max={1} step={0.01} rest={1} />
			<Slider label="Top K" help={t("preset.topKHelp")} bind:value={options.topK} min={0} max={200} step={1} rest={0} />
		</div>
	</Group>
	<Group title={t("preset.regex")}>
		{#snippet actions()}
			{#if preset.rawJson !== preset.dataJson}<OriginalImport raw={preset.rawJson} name={preset.name} />{/if}
			<IconButton icon="plus" label={t("regex.new")} onclick={() => (adding = true)} />
		{/snippet}
		<p class="note">{t("preset.regexHelp")}</p>
		{#if regex.length}
			<RegexGroup name={preset.name} items={[regexItem]} onpreset={scripts => (regex = scripts)} />
		{/if}
	</Group>
	{#if adding}
		<RegexDialog script={blank()} onsave={script => (regex = [...regex, script])} onclose={() => (adding = false)} />
	{/if}
	<Group title={t("preset.blocks")}>
		{#snippet actions()}<IconButton icon="plus" label={t("preset.addBlock")} onclick={add} />{/snippet}
		<p class="note">{t("preset.blocksHelp")}</p>
		<ol {@attach sorting.list}>
			{#each blocks as { key, block }, i (key)}
				<li class:off={!block.enabled} class:held={sorting.held === i}>
					<div class="head">
						<button type="button" class="grip" data-grip aria-label={t("side.reorder", { name: block.name })} {...sorting.grip(i)}><Icon name="grip" small /></button>
						<button type="button" class="toggle" aria-expanded={open === key} onclick={() => (open = open === key ? null : key)}>
							<span class="caret"><Icon name="forward" small /></span><span class="name">{block.name}</span>
						</button>
						{#if block.marker || isHistory(block)}<Badge tone="accent">{t(isHistory(block) ? "preset.history" : "preset.filled")}</Badge>
						{:else if block.injectionPosition === 1}<Badge tone="accent">{t("preset.atDepth", { depth: String(block.injectionDepth) })}</Badge>{/if}
						{#if block.injectionTrigger.length}<Badge tone="accent">{timesOf(block).map(time => t(`preset.time.${time}`)).join(", ") || t("preset.timeOther")}</Badge>{/if}
						<Switch label={t("side.use", { name: block.name })} checked={block.enabled} onchange={on => (block.enabled = on)} />
					</div>
					{#if open === key}
						<div class="body">
							<label><span>{t("providers.name")}</span><input bind:value={block.name} /></label>
							{#if block.marker || isHistory(block)}
								<p class="note">{t(isHistory(block) ? "preset.historyHelp" : "preset.filledHelp")}</p>
							{:else}
								<div class="two">
									<div><span aria-hidden="true">{t("preset.role")}</span><Select label={t("preset.role")} value={block.role} options={["system", "user", "assistant"].map(value => ({ value, label: t(`preset.${value as "system" | "user" | "assistant"}`) }))} onchange={role => (block.role = role)} /></div>
									<div><span aria-hidden="true">{t("preset.position")}</span><Select label={t("preset.position")} value={String(block.injectionPosition)} options={[{ value: "0", label: t("preset.inOrder") }, { value: "1", label: t("preset.inChat") }]} onchange={at => (block.injectionPosition = Number(at))} /></div>
								</div>
								{#if block.injectionPosition === 1}<label><span>{t("side.depth")}</span><input type="number" min="0" max="999" value={block.injectionDepth} onchange={e => (block.injectionDepth = Math.max(0, Math.round(e.currentTarget.valueAsNumber) || 0))} /></label>{/if}
								<div class="when" role="group" aria-label={t("preset.when")}>
									<span aria-hidden="true">{t("preset.when")}</span>
									<div>
										<button type="button" class="sc-press" aria-pressed={!block.injectionTrigger.length} onclick={() => (block.injectionTrigger = [])}>{t("preset.always")}</button>
										{#each times as time (time)}<button type="button" class="sc-press" aria-pressed={timesOf(block).includes(time)} onclick={() => (block.injectionTrigger = atTimes(block, time))}>{t(`preset.time.${time}`)}</button>{/each}
									</div>
								</div>
								<label><span>{t("preset.content")}</span><textarea rows="4" bind:value={block.content}></textarea></label>
								<Button look="danger" onclick={() => (blocks = blocks.filter(b => b.key !== key))}><Icon name="trash" small />{t("preset.deleteBlock")}</Button>
							{/if}
						</div>
					{/if}
				</li>
			{/each}
		</ol>
	</Group>
	<Group><PresetPrompts bind:overrides /></Group>
</div>

<style>
	.editor, .options {
		display: flex;
		flex-direction: column;
		min-width: 0;
		gap: var(--space-16);
	}
	.options {
		gap: var(--space-8);
		padding-block: var(--space-8);
	}
	.note {
		padding-block: var(--space-6);
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.body input, .body textarea {
		width: 100%;
		min-height: var(--height-property);
		padding: var(--space-6) var(--space-12);
		border: 0;
		border-radius: var(--radius-control);
		background: var(--color-input);
		color: var(--color-text);
		font: var(--text-body);
	}
	.body textarea { resize: vertical; }
	ol {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		border-radius: var(--radius-control);
		background-color: var(--color-card);
		--color-input: var(--color-input-card);
	}
	.held {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		padding: var(--space-2) var(--space-6) var(--space-2) var(--space-2);
	}
	.head .grip {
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
	.toggle {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-4);
		min-width: 0;
		min-height: var(--height-control);
		padding: 0;
		border: 0;
		background: transparent;
		font: var(--text-body-medium);
		text-align: left;
	}
	.caret {
		display: inline-flex;
	}
	[aria-expanded="true"] .caret {
		transform: rotate(90deg);
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.off .name {
		color: var(--color-text-soft);
		text-decoration: line-through;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-4) var(--space-12) var(--space-12);
	}
	.body span {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-8);
	}
	.when > div {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-4);
	}
	.when button {
		--press-rest: var(--color-input);
		min-height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	.when,
	.two > div,
	.body label {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
</style>
