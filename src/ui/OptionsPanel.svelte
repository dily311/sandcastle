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
	}
</script>

<script lang="ts">
	import { tick } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import Icon from "./Icon.svelte";
	import type { IconName } from "./icons";
	import Popover from "./Popover.svelte";

	/** Settings one per line. Each opens its choices in the same panel, however many there are. */
	let { label, icon, settings, onreset }: { label: string; icon: IconName; settings: Setting[]; onreset?: () => void } = $props();
	/** Longer lists get a search field. */
	const MANY = 8;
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

<Popover {label} {icon} role="dialog" changes>
	<div class="body" bind:this={body} {@attach restart}>
		{#if current}
			<div class="top">
				<button type="button" class="title" onclick={() => go(null)}><Icon name="back" small /><b>{current.label}</b></button>
				{#if current.choices.length > MANY}
					<label>
						<Icon name="search" small /><span class="sr-only">{t("common.search")}</span>
						<input type="search" placeholder={t("common.search")} bind:value={query} />
					</label>
				{/if}
			</div>
			{@render radios(current.label, shown, current.extra ? undefined : () => go(null))}
			{#if !shown.length}<p>{t("common.noMatch")}</p>{/if}
			{#if current.extra}<div class="extra">{@render radios(t("common.direction"), current.extra)}</div>{/if}
		{:else}
			{#each settings as setting (setting.id)}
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
		width: min(16rem, calc(100vw - 2rem));
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		min-height: 2.25rem;
		padding: 0 var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		font-size: var(--fs-secondary);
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
	.next {
		display: inline-flex;
		color: var(--text-secondary);
		transform: scaleX(-1);
	}
	.top {
		position: sticky;
		z-index: 1;
		top: calc(-1 * var(--space-1));
		padding-bottom: var(--space-1);
		background: var(--bg-main);
	}
	.title {
		padding: 0 var(--space-2);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: 2.25rem;
		padding: 0 var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	label:focus-within {
		outline: 2px solid var(--focus-ring);
		outline-offset: -2px;
	}
	input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text-primary);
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
