<script lang="ts">
	import { _ } from "svelte-i18n";
	import { RefreshCw } from "@lucide/svelte";
	import { Button } from "$shared/ui";
	import BudgetLimits from "./BudgetLimits.svelte";
	import Group from "./Group.svelte";
	import Section from "./Section.svelte";
	import { settingsStore, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
	}

	let { store = settingsStore }: Props = $props();
	let loading = $state(false);

	async function reload() {
		loading = true;
		try {
			await store.load();
		} catch {
			// error toast handled by IPC client
		} finally {
			loading = false;
		}
	}
</script>

<Section title={$_("settings.budget.title")} lead={$_("settings.budget.lead")}>
	{#snippet actions()}
		<Button size="sm" disabled={loading} onclick={reload}>
			{#snippet icon()}<RefreshCw />{/snippet}{$_("common.refresh")}
		</Button>
	{/snippet}

	<Group title={$_("settings.budget.limits")}>
		<BudgetLimits {store} />
	</Group>
</Section>
