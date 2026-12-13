<script lang="ts">
	import { _ } from "svelte-i18n";
	import { ChevronLeft, KeyRound } from "@lucide/svelte";
	import { Button, Field, IconButton, Input, Select, Switch } from "$shared/ui";
	import { findProviderPreset, PROVIDER_PRESETS } from "./providers";
	import type { ProviderProfile, SaveProfileInput } from "./settingsStore";

	interface Props {
		profile: ProviderProfile | null;
		defaultWhenNew?: boolean;
		onsave: (input: SaveProfileInput, apiKey: string | null) => Promise<void>;
		oncancel: () => void;
	}

	let { profile, defaultWhenNew = false, onsave, oncancel }: Props = $props();

	const firstPreset = PROVIDER_PRESETS[0];
	const isNew = $derived(profile === null);

	let provider = $state("");
	let name = $state("");
	let model = $state("");
	let baseUrl = $state("");
	let isDefault = $state(false);
	let apiKey = $state("");
	let clearKey = $state(false);
	let saving = $state(false);

	$effect(() => {
		if (profile) {
			provider = profile.provider;
			name = profile.name;
			model = profile.model;
			baseUrl = profile.baseUrl ?? "";
			isDefault = profile.isDefault;
		} else {
			provider = firstPreset.value;
			name = firstPreset.label;
			model = firstPreset.defaultModel;
			baseUrl = firstPreset.defaultBaseUrl;
			isDefault = defaultWhenNew;
		}
		apiKey = "";
		clearKey = false;
	});

	const selectedPreset = $derived(findProviderPreset(provider));
	const keySaved = $derived((profile?.keySaved ?? false) && !clearKey);
	const canSave = $derived(
		!saving && name.trim().length > 0 && provider.trim().length > 0 && model.trim().length > 0,
	);

	const providerOptions = $derived.by(() => {
		const opts = PROVIDER_PRESETS.map((p) => ({ value: p.value, label: p.label }));
		if (provider && !opts.some((o) => o.value === provider)) {
			opts.push({ value: provider, label: provider });
		}
		return opts;
	});

	function handleProviderChange(next: string) {
		const prev = findProviderPreset(provider);
		const target = findProviderPreset(next);
		provider = next;
		if (!target) return;
		if (!name || name === prev?.label) name = target.label;
		if (!model || model === prev?.defaultModel) model = target.defaultModel;
		if (!baseUrl || baseUrl === prev?.defaultBaseUrl) baseUrl = target.defaultBaseUrl;
	}

	async function handleSubmit(e: Event) {
		e.preventDefault();
		if (!canSave) return;
		saving = true;
		const keyPayload = apiKey.length > 0 ? apiKey : clearKey ? "" : null;
		try {
			await onsave(
				{
					id: profile?.id,
					name: name.trim(),
					provider: provider.trim(),
					baseUrl: baseUrl.trim() || null,
					model: model.trim(),
					isDefault,
					meta: profile?.meta,
				},
				keyPayload,
			);
			apiKey = "";
			clearKey = false;
		} catch {
			// error toast handled by IPC client
		} finally {
			saving = false;
		}
	}
</script>

<form class="editor" onsubmit={handleSubmit}>
	<div class="crumb">
		<IconButton label={$_("settings.providers.backAria")} size="sm" onclick={oncancel}>
			<ChevronLeft />
		</IconButton>
		<span>{$_("settings.providers.title")}</span>
	</div>

	<header class="head">
		<h1>{isNew ? $_("settings.providers.addTitle") : name || $_("settings.providers.editTitle")}</h1>
		<div class="btns">
			<Button variant="ghost" onclick={oncancel}>{$_("common.cancel")}</Button>
			<Button type="submit" variant="primary" loading={saving} disabled={!canSave}>
				{$_("common.save")}
			</Button>
		</div>
	</header>
	<p class="lead">{$_("settings.providers.lead")}</p>

	<div class="card form">
		<div class="two">
			<Field label={$_("settings.providers.providerLabel")} for="provider-kind">
				<Select
					id="provider-kind"
					value={provider}
					options={providerOptions}
					onchange={(e) => handleProviderChange(e.currentTarget.value)}
				/>
			</Field>
			<Field label={$_("settings.providers.nameLabel")} for="provider-name" required>
				<Input id="provider-name" bind:value={name} placeholder={selectedPreset?.label} />
			</Field>
		</div>
		<div class="two">
			<Field label={$_("settings.providers.modelLabel")} for="provider-model" required>
				<Input id="provider-model" bind:value={model} placeholder={selectedPreset?.defaultModel} />
			</Field>
			<Field
				label={$_("settings.providers.baseUrlLabel")}
				for="provider-url"
				hint={$_("settings.providers.baseUrlHint")}
			>
				<Input id="provider-url" bind:value={baseUrl} placeholder={selectedPreset?.defaultBaseUrl || "https://"} />
			</Field>
		</div>
	</div>

	<h2>{$_("settings.providers.authHeading")}</h2>
	<div class="card form">
		<Field
			label={$_("settings.providers.apiKeyLabel")}
			for="provider-api-key"
			hint={isNew
				? undefined
				: keySaved
					? $_("settings.providers.keySavedHint")
					: $_("settings.providers.keyMissingHint")}
		>
			<div class="inline">
				<Input
					id="provider-api-key"
					type="password"
					bind:value={apiKey}
					placeholder={keySaved
						? $_("settings.providers.keySavedPlaceholder")
						: $_("settings.providers.keyEmptyPlaceholder")}
					autocomplete="off"
				>
					{#snippet leading()}<KeyRound />{/snippet}
				</Input>
				{#if keySaved}
					<Button variant="ghost" onclick={() => (clearKey = true)}>
						{$_("settings.providers.deleteKeyBtn")}
					</Button>
				{/if}
			</div>
		</Field>

		<Switch bind:checked={isDefault} label={$_("settings.providers.setDefault")} />
	</div>
</form>

<style>
	.editor {
		display: flex;
		flex-direction: column;
	}
	.crumb {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin: calc(var(--space-4) * -1) 0 var(--space-2) calc(var(--space-2) * -1);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
	}
	h1 {
		font-size: var(--text-xl);
	}
	h2 {
		margin: var(--space-6) 0 var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.btns {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.lead {
		margin: var(--space-1) 0 var(--space-4);
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.card {
		padding: var(--space-4) var(--space-5);
		border-radius: var(--radius-lg);
		background: var(--bg-sunken);
	}
	.form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-3);
	}
	.inline {
		display: flex;
		gap: var(--space-2);
	}
	.inline > :global(:first-child) {
		flex: 1;
	}
	@media (max-width: 640px) {
		.two {
			grid-template-columns: 1fr;
		}
	}
</style>
