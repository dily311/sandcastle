<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ChevronLeft } from "@lucide/svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Button, IconButton, Select } from "$shared/ui";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import { settingsStore, type ProviderProfile, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
		onback: () => void;
		onopenprompts?: () => void;
	}

	let { store = settingsStore, onback, onopenprompts }: Props = $props();
	const settings = $derived(store.state);

	let saving = $state(false);

	const defaultProfile = $derived<ProviderProfile | undefined>(
		$settings.providers.find((p) => p.isDefault) ?? $settings.providers[0],
	);

	const selectedProfileId = $derived.by(() => {
		const saved = $settings.memoryProfile;
		if (saved && $settings.providers.some((p) => p.id === saved)) {
			return saved;
		}
		return defaultProfile?.id ?? "";
	});

	const profileOptions = $derived(
		$settings.providers.map((p) => {
			const base = p.isDefault ? `${p.name} (${$_("common.default")})` : p.name;
			return {
				value: p.id,
				label: p.model ? `${base} · ${p.model}` : base,
			};
		}),
	);

	async function handleProfileChange(profileId: string) {
		if (!profileId || saving) return;
		saving = true;
		try {
			await store.setMemoryProfile(profileId);
			toasts.success($_("settings.more3.savedToast"));
		} catch {
			// error toast handled by IPC client
		} finally {
			saving = false;
		}
	}
</script>

<div class="crumb">
	<IconButton label={$_("settings.memorySec.backToPluginsAria")} size="sm" onclick={onback}>
		<ChevronLeft />
	</IconButton>
	<span>{$_("corePlugins.title")}</span>
</div>

<Section title={$_("settings.memorySec.title")} lead={$_("settings.memorySec.lead")}>
	<Group title={$_("settings.memorySec.modelGroup")}>
		<Row label={$_("settings.memorySec.diaryModel")} desc={$_("settings.memorySec.diaryModelDesc")}>
			{#if profileOptions.length > 0}
				<Select
					value={selectedProfileId}
					options={profileOptions}
					aria-label={$_("settings.memorySec.diaryModel")}
					disabled={saving}
					onchange={(e) => void handleProfileChange(e.currentTarget.value)}
				/>
			{:else}
				<span class="empty-hint">{$_("settings.memorySec.noProfiles")}</span>
			{/if}
		</Row>
	</Group>

	{#if onopenprompts}
		<Group title={$_("settings.memorySec.promptsGroup")}>
			<Row label={$_("settings.prompts.title")} desc={$_("settings.memorySec.promptsRowDesc")} nowrap>
				<Button size="sm" variant="secondary" onclick={onopenprompts}>
					{$_("common.edit")}
				</Button>
			</Row>
		</Group>
	{/if}
</Section>

<style>
	.crumb {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin: calc(var(--space-4) * -1) 0 var(--space-2) calc(var(--space-2) * -1);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.empty-hint {
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
</style>
