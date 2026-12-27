<script lang="ts">
	import { serviceName } from "$/app/services";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Icon from "$/ui/Icon.svelte";
	import ConnectProvider from "./ConnectProvider.svelte";
	import Group from "./Group.svelte";
	import ProviderDetail from "./ProviderDetail.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	let { item }: { item?: string } = $props();
	const app = useApp();
	const profile = $derived(app.providers.get(item));
	const open = (id: string) => app.router.go({ page: "settings", tab: "providers", item: id });
</script>

{#if item === "new"}
	<ConnectProvider />
{:else if profile}
	{#key profile.id}<ProviderDetail {profile} />{/key}
{:else}
	<Section title={t("settings.providers")} lead={t("settings.providersLead")}>
		{#snippet actions()}<Button look="primary" onclick={() => open("new")}><Icon name="plus" small />{t("providers.add")}</Button>{/snippet}
		{#if app.providers.list.length}
			<Group>
				{#each app.providers.list as p (p.id)}
					<Row label={p.name} help={`${serviceName(p)} · ${p.defaultModel}`}>
						{#if p.id === app.settings?.defaultProfileId}<span class="badge">{t("providers.default")}</span>{/if}
						<Button aria-label={t("providers.open", { name: p.name })} onclick={() => open(p.id)}>{t("settings.open")}</Button>
					</Row>
				{/each}
			</Group>
		{:else if app.loaded}
			<p>{t("providers.none")}</p>
		{/if}
	</Section>
{/if}

<style>
	.badge {
		margin-right: var(--space-8);
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-small);
		background: var(--color-accent-soft);
		font: var(--text-caption-medium);
	}
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
</style>
