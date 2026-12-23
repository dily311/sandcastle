<script lang="ts">
	import { untrack } from "svelte";
	import { serviceName } from "$/app/services";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import type { CatalogModelV1_Serialize as CatalogModel, ProviderProfileV1 as Profile } from "$/lib/bindings";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { dollars, microOf } from "$/ui/money";
	import { showError } from "$/ui/notices.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import ModelPicker from "./ModelPicker.svelte";
	import ReasoningGroup from "./ReasoningGroup.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	let { profile }: { profile: Profile } = $props();
	const app = useApp();
	let name = $state(untrack(() => profile.name));
	let context = $state(untrack(() => String(profile.maxContextTokens)));
	let output = $state(untrack(() => String(profile.maxOutputTokens)));
	let secret = $state("");
	let input = $state("");
	let out = $state("");
	let current = $state.raw<CatalogModel | null>(null);
	let choosing = $state(false);
	let removing = $state(false);
	const isDefault = $derived(app.settings?.defaultProfileId === profile.id);
	const price = $derived(current?.price);

	async function attempt(work: () => Promise<unknown>) {
		try {
			await work();
			return true;
		} catch (error) {
			showError(t("error.save"), error);
			return false;
		}
	}
	async function refreshPrice() {
		current = await app.providers.price(profile.id, profile.defaultModel);
		input = current.price ? String(current.price.input / 1e6) : "";
		out = current.price ? String(current.price.output / 1e6) : "";
	}
	$effect(() => {
		void profile.defaultModel;
		untrack(() => void attempt(refreshPrice));
	});

	async function pick(model: CatalogModel) {
		choosing = false;
		await attempt(async () => {
			const saved = await app.providers.pick(profile, model);
			context = String(saved.maxContextTokens);
			output = String(saved.maxOutputTokens);
			await refreshPrice();
		});
	}
	async function saveLimits() {
		const maxContextTokens = Number(context);
		const maxOutputTokens = Number(output);
		const valid = [maxContextTokens, maxOutputTokens].every(n => Number.isInteger(n) && n > 0) && maxOutputTokens < maxContextTokens;
		if (valid && (await attempt(() => app.providers.save(profile, { maxContextTokens, maxOutputTokens })))) return;
		context = String(profile.maxContextTokens);
		output = String(profile.maxOutputTokens);
	}
	async function savePrice() {
		const [micro, microOut] = [microOf(input), microOf(out)];
		if (micro === undefined || microOut === undefined) return;
		await attempt(async () => {
			current = await app.providers.setPrice(profile.id, profile.defaultModel, { input: micro, output: microOut });
		});
	}
	async function remove() {
		removing = false;
		if (!(await attempt(() => app.providers.remove(profile.id)))) return;
		if (isDefault) await app.change({ defaultProfileId: app.providers.list[0]?.id ?? null });
		app.router.up({ page: "settings", tab: "providers" });
	}
</script>

<Section title={profile.name} lead={serviceName(profile)}>
	<Group title={t("providers.model")}>
		<Row label={profile.defaultModel} help={price ? t("providers.priceLine", { input: dollars(price.input, language()), output: dollars(price.output, language()) }) : undefined}>
			<Button aria-expanded={choosing} onclick={() => (choosing = !choosing)}>{t("providers.chooseModel")}</Button>
		</Row>
		{#if choosing}<ModelPicker {profile} onpick={pick} />{/if}
		{#if current && (current.source === "unknown" || current.source === "saved")}
			<div class="prices" class:needed={current.source === "unknown"}>
				<p>{t(current.source === "unknown" ? "providers.priceNeeded" : "providers.priceSaved")}</p>
				<TextField label={t("providers.priceInput")} inputmode="decimal" bind:value={input} onchange={savePrice} />
				<TextField label={t("providers.priceOutput")} inputmode="decimal" bind:value={out} onchange={savePrice} />
			</div>
		{/if}
	</Group>
	<Group title={t("providers.details")}>
		<Row label={t("providers.name")}>
			<TextField bare label={t("providers.name")} bind:value={name} maxlength={80} onchange={() => (name.trim() ? attempt(() => app.providers.save(profile, { name: name.trim() })) : (name = profile.name))} />
		</Row>
		<Row label={t("providers.context")} help={t("providers.contextHelp")}>
			<TextField bare label={t("providers.context")} inputmode="numeric" bind:value={context} onchange={saveLimits} />
		</Row>
		<Row label={t("providers.output")} help={t("providers.outputHelp")}>
			<TextField bare label={t("providers.output")} inputmode="numeric" bind:value={output} onchange={saveLimits} />
		</Row>
		<ReasoningGroup model={profile.defaultModel} />
		{#if !profile.baseUrl.startsWith("http://") && profile.providerKind !== "fake"}
			<Row label={t("providers.key")} help={t(profile.hasSecret ? "providers.keySaved" : "providers.keyMissing")}>
				<form
					onsubmit={async e => {
						e.preventDefault();
						if (secret.trim() && (await attempt(() => app.providers.setSecret(profile.id, secret)))) secret = "";
					}}
				>
					<TextField bare label={t("providers.newKey")} type="password" placeholder={t("providers.newKey")} bind:value={secret} />
					<Button type="submit" disabled={!secret.trim()}>{t("common.save")}</Button>
				</form>
			</Row>
		{/if}
	</Group>
	<div class="actions">
		<Button disabled={isDefault} onclick={() => app.change({ defaultProfileId: profile.id })}>{t(isDefault ? "providers.isDefault" : "providers.makeDefault")}</Button>
		<Button look="danger" onclick={() => (removing = true)}>{t("providers.remove")}</Button>
	</div>
</Section>

{#if removing}
	<Dialog title={t("providers.removeTitle", { name: profile.name })} onclose={() => (removing = false)}>
		<p>{t("providers.removeBody")}</p>
		<div class="actions end">
			<Button onclick={() => (removing = false)}>{t("common.cancel")}</Button>
			<Button look="danger" onclick={remove}>{t("stories.deleteConfirm")}</Button>
		</div>
	</Dialog>
{/if}

<style>
	.prices {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-2) var(--space-3);
		padding: var(--space-2) 0 var(--space-3);
	}
	.prices p {
		grid-column: 1 / -1;
	}
	.needed p {
		color: var(--danger);
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	form {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	form :global(button) {
		background: var(--bg-main);
	}
	.actions {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
		margin-top: var(--space-5);
	}
	.end {
		justify-content: flex-end;
		margin-top: 0;
	}
</style>
