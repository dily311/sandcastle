<script lang="ts">
	import { custom, services, type Service } from "$/app/services";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	let service = $state.raw<Service | null>(null);
	let name = $state("");
	let baseUrl = $state("");
	let secret = $state("");
	let busy = $state(false);
	let failure = $state("");
	const local = $derived(baseUrl.trim().startsWith("http://"));
	const ready = $derived(service !== null && (secret.trim() !== "" || local) && (service.id !== "custom" || baseUrl.trim() !== ""));

	function choose(next: Service) {
		service = next;
		name = next.name;
		baseUrl = next.baseUrl;
		secret = "";
		failure = "";
	}
	async function connect(e: SubmitEvent) {
		e.preventDefault();
		if (!service || !ready || busy) return;
		busy = true;
		failure = "";
		try {
			const profile = await app.providers.connect(service, name.trim() || service.name || baseUrl.trim(), baseUrl.trim(), local ? "" : secret);
			secret = "";
			if (!app.providers.get(app.settings?.defaultProfileId)) await app.change({ defaultProfileId: profile.id });
			app.router.replace({ page: "settings", tab: "providers", item: profile.id });
		} catch (error) {
			failure = explain(error);
		} finally {
			busy = false;
		}
	}
</script>

<Section title={t("providers.add")} lead={t("providers.addLead")}>
	<div class="services" role="radiogroup" aria-label={t("providers.service")}>
		{#each [...services, custom] as s (s.id)}
			<button type="button" role="radio" aria-checked={s.id === service?.id} onclick={() => choose(s)}>{s.name || t("providers.custom")}</button>
		{/each}
	</div>
	{#if service}
		<Group title={service.name || t("providers.custom")}>
			<form onsubmit={connect}>
				<TextField label={t("providers.name")} bind:value={name} maxlength={80} />
				{#if service.id === "custom"}
					<TextField label={t("providers.address")} placeholder="https://…/v1" inputmode="url" bind:value={baseUrl} />
				{:else if service.kind === "vertex"}
					<TextField label={t("providers.region")} bind:value={baseUrl} />
				{/if}
				{#if service.kind === "vertex"}
					<TextField label={t("providers.serviceAccount")} rows={5} bind:value={secret} />
				{:else if !local}
					<TextField label={t("providers.key")} type="password" bind:value={secret} />
				{/if}
				{#if service.keys}<p>{t("providers.keyFrom", { place: service.keys })}</p>{/if}
				{#if failure}<p class="failure" role="alert">{failure}</p>{/if}
				<div><Button look="primary" type="submit" disabled={!ready || busy}>{t(busy ? "providers.connecting" : "providers.connect")}</Button></div>
			</form>
		</Group>
	{/if}
</Section>

<style>
	.services {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, 9rem), 1fr));
		gap: var(--space-2);
	}
	button {
		min-height: 3.5rem;
		padding: var(--space-2) var(--space-3);
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
		text-align: left;
	}
	button:hover {
		background: var(--bg-hover);
	}
	button[aria-checked="true"] {
		background: var(--bg-active);
		box-shadow: 0 0 0 2px var(--text-secondary);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-3) 0;
	}
	p {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.failure {
		color: var(--danger);
	}
</style>
