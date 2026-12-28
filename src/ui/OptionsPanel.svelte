<script lang="ts" module>
	import type { IconName } from "./icons";

	export interface Choice {
		label: string;
		checked: boolean;
		pick: () => void;
	}
	export interface Setting {
		id: string;
		icon?: IconName;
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
				class="sc-press sc-press-inset"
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
				<button type="button" class="title sc-press sc-press-inset" onclick={() => go(null)}><Icon name="back" small /><b>{current.label}</b></button>
				{#if current.choices.length > MANY}
					<label class="sc-field">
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
				<button type="button" class="sc-press sc-press-inset" data-setting={setting.id} onclick={() => go(setting.id)}>
					{#if setting.icon}<Icon name={setting.icon} small />{/if}<span class="name">{setting.label}</span><small>{chosen(setting)}</small><span class="next"><Icon name="forward" small /></span>
				</button>
			{/each}
			{#if onreset}<button type="button" class="sc-press sc-press-inset" onclick={onreset}>{t("common.reset")}</button>{/if}
		{/if}
	</div>
</Popover>

<style>
	.body {
		width: min(var(--width-options), calc(100vw - var(--space-32)));
	}
	:global(.sheet) > .body {
		width: 100%;
	}
	button {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		width: 100%;
		min-height: var(--height-row);
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
	}
	button > span:first-child:not(:global(.icon)),
	.name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	[aria-checked="true"] {
		font: var(--text-body-medium);
	}
	small {
		max-width: 50%;
		overflow: hidden;
		color: var(--color-text-faint);
		font: var(--text-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.next {
		display: inline-flex;
		color: var(--color-text-faint);
	}
	.top {
		position: sticky;
		z-index: var(--layer-content);
		top: calc(-1 * var(--space-4));
		padding-bottom: var(--space-4);
		background-color: var(--color-popover);
	}
	label {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-control);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-input);
		color: var(--color-text-faint);
	}
	input {
		flex: 1;
		min-width: 0;
		outline: 0;
		color: var(--color-text);
	}
	.extra {
		margin-top: var(--space-4);
		padding-top: var(--space-4);
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	p {
		padding: var(--space-8);
		color: var(--color-text-soft);
	}
</style>
