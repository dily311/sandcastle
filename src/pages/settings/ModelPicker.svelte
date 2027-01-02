<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import type { CatalogModelV1_Serialize as CatalogModel, ProviderProfileV1_Serialize as Profile } from "$/lib/bindings";
	import { dollars } from "$/ui/money";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import TextField from "$/ui/TextField.svelte";
	import AddModel from "./AddModel.svelte";

	interface Props {
		profile: Profile;
		current?: string;
		/** In a panel that scrolls by itself. */
		floating?: boolean;
		/** Whether a model can be added here, though it floats. */
		adds?: boolean;
		/** Which models to show before anything is searched for. */
		fits?: (id: string) => boolean;
		/** Models the provider has but does not list. */
		known?: readonly string[];
		/** What choosing none is called. */
		usual?: string;
		onusual?: () => void;
		onpick: (model: CatalogModel) => void;
	}
	let { profile, current = profile.defaultModel, floating = false, adds = !floating, fits = () => true, known = [], usual, onusual, onpick }: Props = $props();
	const app = useApp();
	/** Some services list hundreds. Typing narrows them down. */
	const SHOWN = 60;
	const load = $derived(app.providers.catalog(profile.id));
	let query = $state("");
	const words = $derived(query.trim().toLowerCase());
	let adding = $state(false);
	const describe = (m: CatalogModel) =>
		[
			m.source === "built_in" && !m.price ? "" : m.price ? t("providers.priceShort", { input: dollars(m.price.input, language()), output: dollars(m.price.output, language()) }) : t("providers.noPrice"),
			m.contextTokens && t("providers.contextShort", { tokens: m.contextTokens.toLocaleString(language(), { notation: "compact" }) }),
		]
			.filter(Boolean)
			.join(" · ");
</script>

{#snippet option(model: CatalogModel, label: string, detail: string)}
	<button type="button" role="option" aria-selected={model.id === current} onclick={() => onpick(model)}><b>{label}</b><span>{detail}</span></button>
{/snippet}

<div class="picker" class:floating>
	<div class="search"><TextField label={t("providers.searchModel")} type="search" bare={floating} data-first placeholder={floating ? t("providers.searchModel") : undefined} bind:value={query} /></div>
	{#await load}
		<p role="status">{t("start.waiting")}</p>
	{:then models}
		{@const all = [...known.filter(id => !models.some(m => m.id === id)).map((id): CatalogModel => ({ id, contextTokens: null, maxOutputTokens: null, price: null, source: "built_in" })), ...models]}
		{@const found = all.filter(m => (words ? m.id.toLowerCase().includes(words) : fits(m.id)))}
		<div class="list" role="listbox" aria-label={t("providers.model")}>
			{#if usual && !words}<button type="button" role="option" aria-selected={!current} onclick={onusual}><b>{usual}</b></button>{/if}
			{#each found.slice(0, SHOWN) as model (model.id)}{@render option(model, model.id, describe(model))}{/each}
		</div>
		{#if !found.length}<p>{t("providers.noModel")}</p>{/if}
		{#if found.length > SHOWN}<p>{t("common.more", { count: String(found.length - SHOWN) })}</p>{/if}
	{:catch error}
		<p role="alert">{explain(error)}</p>
	{/await}
	{#if adding}
		<AddModel {profile} name={query.trim()} onadd={onpick} oncancel={() => (adding = false)} />
	{:else if adds}
		<Button onclick={() => (adding = true)}><Icon name="plus" small />{t("providers.addModel")}</Button>
	{/if}
</div>

<style>
	.picker {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-8) 0 var(--space-12);
	}
	.floating {
		padding: 0;
	}
	.floating .search {
		position: sticky;
		z-index: var(--layer-content);
		top: 0;
	}
	.floating .list {
		max-height: none;
		overflow: visible;
	}
	.list {
		max-height: 22rem;
		overflow-y: auto;
		border-radius: var(--radius-control);
		background: var(--color-popover);
	}
	.list button {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: var(--space-8) var(--space-12);
		border: 0;
		background: transparent;
		text-align: left;
	}
	.list button:hover,
	.list button:focus-visible {
		background-image: linear-gradient(var(--color-hover) 0 0);
	}
	[aria-selected="true"] {
		background: var(--color-selected);
		color: var(--color-on-selected);
	}
	b {
		font: var(--text-body-medium);
	}
	span,
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
</style>
