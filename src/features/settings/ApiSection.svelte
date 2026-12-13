<script lang="ts">
	import { _ } from "svelte-i18n";
	import { KeyRound, Pencil, Plus, Trash2 } from "@lucide/svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Badge, Button, EmptyState, IconButton } from "$shared/ui";
	import Group from "./Group.svelte";
	import { formatTypeOf, isKeylessLocalProfile } from "./providers";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import { settingsStore, type ProviderProfile, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
		onedit: (id: string) => void;
	}

	let { store = settingsStore, onedit }: Props = $props();
	const settings = $derived(store.state);

	async function remove(a: ProviderProfile) {
		if (
			!(await confirmAction({
				title: $_("settings.more.deleteApiTitle"),
				message: $_("settings.more.deleteApiMsg", { values: { name: a.name } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		) {
			return;
		}
		try {
			await store.deleteProfile(a.id);
			toasts.success($_("settings.providers.deletedToast"));
		} catch {
			// error toast handled by IPC client
		}
	}
</script>

<Section title={$_("settings.apiSec.title")} lead={$_("settings.apiSec.lead")}>
	{#snippet actions()}
		<Button size="sm" variant="primary" onclick={() => onedit("new")}>
			{#snippet icon()}<Plus />{/snippet}{$_("settings.apiSec.add")}
		</Button>
	{/snippet}
	{#if $settings.providers.length}
		<Group>
			{#each $settings.providers as a (a.id)}
				<Row label={a.name} desc={a.model ? `${a.provider} · ${a.model}` : a.provider}>
					{#if a.isDefault}<Badge tone="accent">{$_("common.default")}</Badge>{/if}
					{#if !a.keySaved && !isKeylessLocalProfile(a.provider, formatTypeOf(a.provider), a.baseUrl)}
						<Badge tone="warning"><KeyRound /> {$_("settings.apiSec.noKey")}</Badge>
					{/if}
					<IconButton size="sm" label={$_("common.edit")} onclick={() => onedit(a.id)}><Pencil /></IconButton>
					<IconButton size="sm" variant="danger" label={$_("common.delete")} onclick={() => remove(a)}><Trash2 /></IconButton>
				</Row>
			{/each}
		</Group>
	{:else}
		<Group flush>
			<EmptyState title={$_("settings.apiSec.emptyTitle")} description={$_("settings.apiSec.emptyDesc")} />
		</Group>
	{/if}
</Section>
