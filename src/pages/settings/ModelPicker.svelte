<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import type { CatalogModelV1_Serialize as CatalogModel, ProviderProfileV1 as Profile } from "$/lib/bindings";
	import { dollars } from "$/ui/money";
	import TextField from "$/ui/TextField.svelte";

	let { profile, current = profile.defaultModel, floating = false, onpick }: { profile: Profile; current?: string; /** In a panel that scrolls by itself. */ floating?: boolean; onpick: (model: CatalogModel) => void } = $props();
	const app = useApp();
	/** Some services list hundreds. Typing narrows them down. */
	const SHOWN = 60;
	const load = $derived(app.providers.catalog(profile.id));
	let query = $state("");
	const words = $derived(query.trim().toLowerCase());
	const typed = (id: string): CatalogModel => ({ id, contextTokens: null, maxOutputTokens: null, price: null, source: "unknown" });
	const describe = (m: CatalogModel) =>
		[
			m.price ? t("providers.priceShort", { input: dollars(m.price.input, language()), output: dollars(m.price.output, language()) }) : t("providers.noPrice"),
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
		{@const found = models.filter(m => m.id.toLowerCase().includes(words))}
		<div class="list" role="listbox" aria-label={t("providers.model")}>
			{#each found.slice(0, SHOWN) as model (model.id)}{@render option(model, model.id, describe(model))}{/each}
			{#if words && !models.some(m => m.id === query.trim())}{@render option(typed(query.trim()), t("providers.useTyped", { model: query.trim() }), t("providers.noPrice"))}{/if}
		</div>
		{#if found.length > SHOWN}<p>{t("providers.moreModels", { count: String(found.length - SHOWN) })}</p>{/if}
	{:catch error}
		<p role="alert">{explain(error)}</p>
		{#if words}<div class="list" role="listbox" aria-label={t("providers.model")}>{@render option(typed(query.trim()), t("providers.useTyped", { model: query.trim() }), t("providers.noPrice"))}</div>{/if}
	{/await}
</div>

<style>
	.picker {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-2) 0 var(--space-3);
	}
	.floating {
		padding: 0;
		--field: var(--bg-sunken);
	}
	.floating .search {
		position: sticky;
		z-index: 1;
		top: 0;
	}
	.floating .list {
		max-height: none;
		overflow: visible;
	}
	.list {
		max-height: 22rem;
		overflow-y: auto;
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	button {
		display: flex;
		flex-direction: column;
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: 0;
		background: transparent;
		text-align: left;
	}
	button:hover,
	button:focus-visible {
		background: var(--bg-hover);
	}
	[aria-selected="true"] {
		background: var(--bg-active);
	}
	b {
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	span,
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
