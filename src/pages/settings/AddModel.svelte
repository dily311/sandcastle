<script lang="ts">
	import { untrack } from "svelte";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import type { CatalogModelV1_Serialize as CatalogModel, ProviderProfileV1 as Profile } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import { microOf } from "$/ui/money";
	import TextField from "$/ui/TextField.svelte";

	/** A model the provider does not list. Its price keeps it in the list from then on. */
	let { profile, name: typed, onadd, oncancel }: { profile: Profile; name: string; onadd: (model: CatalogModel) => void; oncancel: () => void } = $props();
	const app = useApp();
	let name = $state(untrack(() => typed));
	let input = $state("");
	let output = $state("");
	let problem = $state("");
	const price = $derived.by(() => {
		const [one, other] = [microOf(input), microOf(output)];
		return one === undefined || other === undefined ? null : { input: one, output: other };
	});

	async function add() {
		if (!name.trim() || !price) return;
		try {
			onadd(await app.providers.setPrice(profile.id, name.trim(), price));
			oncancel();
		} catch (error) {
			problem = explain(error);
		}
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Enter" || e.isComposing) return;
		e.preventDefault();
		e.stopPropagation();
		void add();
	}
</script>

<!-- Not a form: it can stand inside one. -->
<div class="add" role="group" aria-label={t("providers.addModel")}>
	<TextField label={t("providers.modelName")} bind:value={name} {onkeydown} />
	<div>
		<TextField label={t("providers.priceInput")} inputmode="decimal" bind:value={input} {onkeydown} />
		<TextField label={t("providers.priceOutput")} inputmode="decimal" bind:value={output} {onkeydown} />
	</div>
	<p>{t("providers.addModelHelp")}</p>
	{#if problem}<p role="alert">{problem}</p>{/if}
	<div class="actions">
		<Button look="text" onclick={oncancel}>{t("common.cancel")}</Button>
		<Button look="primary" disabled={!name.trim() || !price} onclick={add}>{t("story.add")}</Button>
	</div>
</div>

<style>
	.add {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		--field: var(--bg-sunken);
	}
	div > div {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-2);
	}
	.add .actions {
		display: flex;
		justify-content: flex-end;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
</style>
