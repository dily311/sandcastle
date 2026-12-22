<script lang="ts">
	import type { CacheDiagnosticV1_Serialize as Cache, CatalogModelV1_Serialize as CatalogModel, PromptPreviewV1 as Preview } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import { dollars } from "$/ui/money";

	interface Props {
		preview: Preview;
		preset: string;
		price: CatalogModel | null;
		/** The last replies, newest first. */
		caches: Cache[];
		today: string | null;
	}
	let { preview, preset, price, caches, today }: Props = $props();
	const limit = $derived(preview.maxContextTokens);
	const reserved = $derived(preview.maxOutputTokens);
	const system = $derived(preview.inputTokens - preview.historyTokens);
	const total = $derived(preview.inputTokens + reserved);
	const ratio = $derived(limit ? total / limit : 0);
	const n = (value: number) => value.toLocaleString(language());
	const share = (value: number) => `${Math.min(100, (value / limit) * 100)}%`;
	const cost = (tokens: number, rate: number) => (tokens * rate) / 1e6;
	const usd = (micro: number) => dollars(micro, language());
	const last = $derived(caches.find(c => c.actualCachedTokens !== null));
	const hit = $derived(last?.actualCachedTokens ?? 0);
	const cache = $derived(!last ? "idle" : hit > 0 ? "active" : "broken");
	let explained = $state(false);
</script>

<div class="meter">
	<p class="nums"><b class:warn={ratio >= 0.8}>{n(total)}</b><span>/ {t("meter.tokens", { count: n(limit) })}</span><em>{Math.round(ratio * 100)}%</em></p>
	<div class="bar" role="img" aria-label="{t('meter.system', { count: n(system) })}, {t('meter.history', { count: n(preview.historyTokens) })}, {t('meter.reserved', { count: n(reserved) })}">
		<i class="system" style:width={share(system)}></i><i class="history" style:width={share(preview.historyTokens)}></i><i class="reserved" style:width={share(reserved)}></i>
	</div>
	<ul>
		<li><i class="system"></i>{t("meter.system", { count: n(system) })}</li>
		<li><i class="history"></i>{t("meter.history", { count: n(preview.historyTokens) })} {t("meter.messages", { count: n(preview.historyMessages) })}</li>
		<li><i class="reserved"></i>{t("meter.reserved", { count: n(reserved) })}</li>
	</ul>
	{#if ratio >= 0.8}<p class="note">{t("meter.nearLimit")}</p>{/if}
	<p class="note">{t("meter.basis")} · {preset}</p>
	<div class="cost">
		<div class="line">
			<span>{t("meter.cost")} <small>{t("meter.once")}</small></span>
			<button type="button" class={cache} aria-expanded={explained} aria-label="{t('meter.cache')}: {t(`meter.cache.${cache}`)}" title={t(`meter.cache.${cache}`)} onclick={() => (explained = !explained)}><i></i></button>
			{#if price?.price}
				<b>{usd(cost(preview.inputTokens, price.price.input))} ~ {usd(cost(preview.inputTokens, price.price.input) + cost(reserved, price.price.output))}</b>
			{:else}
				<span class="note">{t("providers.noPrice")}</span>
			{/if}
		</div>
		{#if price?.price}
			<p class="note">{t("meter.costInput", { tokens: n(preview.inputTokens), cost: usd(cost(preview.inputTokens, price.price.input)) })} · {t("meter.costOutput", { tokens: n(reserved), cost: usd(cost(reserved, price.price.output)) })}</p>
			<p class="note">{preview.resolvedModel} · {usd(price.price.input)}/{usd(price.price.output)} / 1M</p>
		{/if}
		{#if today}<p class="note">{t("budget.today")} {today}</p>{/if}
		{#if explained}
			<p class="note">{t(`meter.cache.${cache}`)}{#if last} · {t("meter.cacheLast", { cached: n(hit), total: n(last.prefixTokens + last.dynamicTokens) })}{/if}</p>
		{/if}
	</div>
</div>

<style>
	.meter {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		font-size: var(--fs-secondary);
	}
	.nums {
		display: flex;
		align-items: baseline;
		gap: var(--space-1);
		color: var(--text-secondary);
		font-variant-numeric: tabular-nums;
	}
	.nums b {
		color: var(--text-primary);
		font-size: var(--fs-subsection-heading);
	}
	.nums .warn {
		color: var(--danger);
	}
	em {
		margin-left: auto;
		font-style: normal;
	}
	.bar {
		display: flex;
		height: 0.5rem;
		overflow: hidden;
		border-radius: 0.25rem;
		background: var(--bg-active);
	}
	i.system {
		background: var(--text-secondary);
	}
	i.history {
		background: var(--accent);
	}
	i.reserved {
		background: repeating-linear-gradient(135deg, var(--text-secondary) 0 2px, transparent 2px 6px);
	}
	ul {
		display: flex;
		flex-wrap: wrap;
		gap: 0.125rem var(--space-3);
		margin: 0;
		padding: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		list-style: none;
	}
	li {
		display: flex;
		align-items: center;
		gap: 0.3125rem;
	}
	li i {
		width: 0.5rem;
		height: 0.5rem;
		border-radius: 0.125rem;
	}
	.cost {
		display: flex;
		flex-direction: column;
		gap: 0.125rem;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-main);
	}
	.line {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.line > :last-child {
		margin-left: auto;
	}
	.line b {
		color: var(--text-primary);
		font-size: var(--fs-secondary);
		font-variant-numeric: tabular-nums;
	}
	button {
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		border-radius: 0.375rem;
		background: transparent;
	}
	button:hover {
		background: var(--bg-hover);
	}
	button i {
		width: 0.5625rem;
		height: 0.5625rem;
		border-radius: 0.1875rem;
		background: var(--text-secondary);
	}
	.active i {
		background: var(--mood-happy);
		box-shadow: 0 0 0 1px var(--text-secondary);
	}
	.broken i {
		background: var(--danger);
	}
</style>
