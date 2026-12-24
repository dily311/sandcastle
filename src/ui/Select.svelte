<script lang="ts" module>
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";

	export interface Choice<T extends string = string> {
		value: T;
		label: string;
		detail?: string;
		person?: Person;
	}
</script>

<script lang="ts" generics="T extends string">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Face from "./Face.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";
	import SearchField from "./SearchField.svelte";

	/** One of several. A long list can be searched. */
	let { label, value, options, fill = false, tool, onchange }: { label: string; value: T; options: Choice<T>[]; /** As wide as its place. */ fill?: boolean; /** A small button for what is chosen, before the arrow. */ tool?: Snippet; onchange: (value: T) => void } = $props();
	const MANY = 7;
	const PAGE = 60;
	const current = $derived(options.find(o => o.value === value));
	let query = $state("");
	let most = $state(PAGE);
	const words = $derived(query.trim().toLocaleLowerCase());
	const found = $derived(options.filter(o => `${o.label} ${o.detail ?? ""}`.toLocaleLowerCase().includes(words)));

	function onkeydown(e: KeyboardEvent, panel: HTMLElement) {
		const rows = [...panel.querySelectorAll<HTMLElement>("[role=option]")];
		if (e.key === "Enter" && e.target instanceof HTMLInputElement && !e.isComposing) {
			e.preventDefault();
			rows[0]?.click();
		}
		const at = rows.indexOf(document.activeElement as HTMLElement);
		const next = { ArrowDown: at + 1, ArrowUp: at - 1 }[e.key];
		if (next === undefined || !rows.length) return;
		e.preventDefault();
		rows.at(next % rows.length)?.focus();
	}
	/** The one that is chosen may be far down. */
	function restart() {
		query = "";
		most = Math.max(PAGE, options.findIndex(o => o.value === value) + 20);
	}
	const more = (e: Event) => {
		const list = e.currentTarget as HTMLElement;
		if (most < found.length && list.scrollHeight - list.scrollTop - list.clientHeight < 300) most += PAGE;
	};
</script>

<div class="select" class:fill class:tooled={tool}>
	<Popover label="{label}: {current?.label ?? t('side.none')}" icon="down" role="dialog" changes={options.length > MANY} {onkeydown} onopen={restart}>
		{#snippet button()}
			{#if current?.person}<Face person={current.person} size="1.375rem" />{/if}
			<span class="now">{current?.label ?? t("side.none")}</span>
		{/snippet}
		{#snippet children(close)}
			{#if options.length > MANY}<div class="search"><SearchField data-first bind:value={query} /></div>{/if}
			<div class="list" role="listbox" aria-label={label} onscroll={more}>
				{#each found.slice(0, most) as option (option.value)}
					<button
						type="button"
						role="option"
						aria-selected={option.value === value}
						onclick={() => {
							close();
							if (option.value !== value) onchange(option.value);
						}}
					>
						{#if option.person}<Face person={option.person} size="1.75rem" />{/if}
						<span class="text"><span>{option.label}</span>{#if option.detail}<small>{option.detail}</small>{/if}</span>
						{#if option.value === value}<Icon name="check" small />{/if}
					</button>
				{:else}
					<p>{t("common.noMatch")}</p>
				{/each}
			</div>
		{/snippet}
	</Popover>
	{#if tool}<span class="tool">{@render tool()}</span>{/if}
</div>

<style>
	.select {
		position: relative;
		display: flex;
		width: 10rem;
		max-width: 100%;
		min-width: 0;
	}
	.fill {
		width: 100%;
	}
	.now {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-align: left;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tooled .now {
		padding-right: 1.75rem;
	}
	.tool {
		position: absolute;
		top: 50%;
		right: 2.125rem;
		display: flex;
		translate: 0 -50%;
	}
	.tool > :global(button[aria-label]) {
		width: 1.75rem;
		height: 1.75rem;
	}
	.search {
		display: flex;
		padding-bottom: var(--space-15);
	}
	.list {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		max-height: var(--list-max-height);
		overflow-y: auto;
		overscroll-behavior: contain;
	}
	@media (max-width: 900px) {
		.list {
			max-height: 70dvh;
		}
	}
	[role="option"] {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-height: var(--row);
		padding: var(--space-1) var(--space-25);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--row-font);
		text-align: left;
	}
	[role="option"]:hover,
	[role="option"]:focus-visible {
		background: var(--bg-hover);
	}
	[role="option"][aria-selected="true"] {
		background: var(--bg-active);
		font-weight: var(--fw-control);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		min-width: 0;
		overflow-wrap: anywhere;
	}
	small,
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-regular);
	}
	p {
		padding: var(--space-2);
	}
</style>
