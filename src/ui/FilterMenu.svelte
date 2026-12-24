<script lang="ts" module>
	export interface Choice {
		label: string;
		checked: boolean;
		pick: () => void;
	}
	export interface Setting {
		id: string;
		label: string;
		choices: Choice[];
		/** A second choice on the same page, such as the direction of a sort. */
		extra?: Choice[];
		/** A line above, where another kind of setting starts. */
		separated?: boolean;
	}
</script>

<script lang="ts">
	import { tick } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import Popover from "./Popover.svelte";
	import SearchField from "./SearchField.svelte";

	/** What of a list is shown, and in which order. One line each, which opens its choices in the same panel. With `onreset` something differs from the usual, and the button shows it. */
	let { label, settings, look, onreset }: { label: string; settings: Setting[]; look?: "plain" | "small"; onreset?: () => void } = $props();
	/** Longer lists get a search field. */
	const MANY = 7;
	let page = $state<string | null>(null);
	let query = $state("");
	let body = $state<HTMLElement>();
	const current = $derived(settings.find(s => s.id === page));
	const words = $derived(query.trim().toLocaleLowerCase());
	const shown = $derived(current?.choices.filter(c => c.label.toLocaleLowerCase().includes(words)) ?? []);
	const chosen = (s: Setting) => s.choices.find(c => c.checked)?.label ?? "";

	async function go(next: string | null) {
		const from = page;
		page = next;
		query = "";
		await tick();
		const target = next ? "[aria-checked=true]" : `[data-setting="${from}"]`;
		(body?.querySelector<HTMLElement>(target) ?? body?.querySelector("button"))?.focus();
	}
	const restart = () => () => {
		page = null;
		query = "";
	};
</script>

{#snippet radios(name: string, choices: Choice[], then?: () => void)}
	<div role="radiogroup" aria-label={name}>
		{#each choices as choice, i (i)}
			<button
				type="button"
				role="radio"
				aria-checked={choice.checked}
				onclick={() => {
					choice.pick();
					then?.();
				}}><span>{choice.label}</span>{#if choice.checked}<Icon name="check" small />{/if}</button
			>
		{/each}
	</div>
{/snippet}

<Popover {label} icon="filter" {look} pressed={onreset !== undefined} role="dialog" changes>
	<div class="body" bind:this={body} {@attach restart}>
		{#if current}
			<div class="top">
				<button type="button" class="title" onclick={() => go(null)}><Icon name="back" small /><b>{current.label}</b></button>
				{#if current.choices.length > MANY}
					<SearchField bind:value={query} />
				{/if}
			</div>
			{@render radios(current.label, shown, current.extra ? undefined : () => go(null))}
			{#if !shown.length}<p>{t("common.noMatch")}</p>{/if}
			{#if current.extra}<div class="extra">{@render radios(t("common.direction"), current.extra)}</div>{/if}
		{:else}
			{#each settings as setting (setting.id)}
				{#if setting.separated}<hr />{/if}
				<button type="button" data-setting={setting.id} onclick={() => go(setting.id)}>
					<span>{setting.label}</span><small>{chosen(setting)}</small><span class="next"><Icon name="back" small /></span>
				</button>
			{/each}
			{#if onreset}<button type="button" onclick={onreset}>{t("common.reset")}</button>{/if}
		{/if}
	</div>
</Popover>

<style>
	.body {
		min-width: min(16.25rem, 100%);
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-height: var(--row);
		padding: 0 var(--space-25);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--row-font);
		text-align: left;
	}
	button:hover,
	button:focus-visible {
		background: var(--bg-hover);
	}
	button > span:first-child {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	[aria-checked="true"] {
		font-weight: var(--fw-bold);
	}
	small {
		max-width: 50%;
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button:is(:hover, :focus-visible) :is(small, .next) {
		color: var(--text-primary);
	}
	hr {
		height: 1px;
		margin: var(--space-1) var(--space-25);
		border: 0;
		background: var(--line);
	}
	.next {
		display: inline-flex;
		color: var(--text-secondary);
		transform: scaleX(-1);
	}
	.top {
		position: sticky;
		z-index: 1;
		top: 0;
		padding-bottom: var(--space-1);
		background: var(--bg-raised);
	}
	.title {
		padding: 0 var(--space-2);
	}
	.extra {
		margin-top: var(--space-1);
		padding: var(--space-1);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
	}
	p {
		padding: var(--space-2) var(--space-3);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
