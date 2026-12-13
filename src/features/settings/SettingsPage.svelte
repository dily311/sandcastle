<script lang="ts">
	import "$/lib/utils/i18n";
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { Blocks, BookOpen, KeyRound, Pencil, Plus, Trash2, Wallet } from "@lucide/svelte";
	import ImportButton from "$/features/library/ImportButton.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Badge, Button, ConfirmHost, EmptyState, IconButton, Input, Switch, Toasts } from "$shared/ui";
	import Group from "./Group.svelte";
	import ProviderEditor from "./ProviderEditor.svelte";
	import { isKeylessLocalProfile, providerLabel } from "./providers";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import {
		settingsStore,
		type CorePluginId,
		type ProviderProfile,
		type SaveProfileInput,
		type SettingsRepository,
	} from "./settingsStore";

	type SectionId = "providers" | "library" | "budget" | "plugins";
	type EditorState = { mode: "new" } | { mode: "edit"; profile: ProviderProfile };

	let { store = settingsStore }: { store?: SettingsRepository } = $props();

	const settings = $derived(store.state);
	let active = $state<SectionId>("providers");
	let editing = $state<EditorState | null>(null);

	onMount(() => {
		void store.load().catch(() => {});
	});

	const navItems = $derived<{ id: SectionId; label: string; icon: typeof KeyRound }[]>([
		{ id: "providers", label: $_("settings.providers.title"), icon: KeyRound },
		{ id: "library", label: $_("settings.library.title"), icon: BookOpen },
		{ id: "budget", label: $_("settings.budget.title"), icon: Wallet },
		{ id: "plugins", label: $_("settings.plugins.title"), icon: Blocks },
	]);

	const pluginText = $derived<Record<CorePluginId, { name: string; desc: string }>>({
		phone: {
			name: $_("settings.plugins.items.phone.name"),
			desc: $_("settings.plugins.items.phone.desc"),
		},
		memory: {
			name: $_("settings.plugins.items.memory.name"),
			desc: $_("settings.plugins.items.memory.desc"),
		},
		schedule: {
			name: $_("settings.plugins.items.schedule.name"),
			desc: $_("settings.plugins.items.schedule.desc"),
		},
	});

	function parseBudgetInput(raw: string): number | null {
		const trimmed = raw.trim();
		if (!trimmed) return null;
		const parsed = Number(trimmed);
		if (!Number.isFinite(parsed) || parsed < 0) return null;
		return parsed;
	}

	function jumpTo(id: SectionId) {
		editing = null;
		active = id;
		document.getElementById(`settings-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" });
	}

	async function handleSaveProfile(input: SaveProfileInput, apiKey: string | null) {
		await store.saveProfile(input, apiKey);
		editing = null;
		toasts.success($_("settings.providers.savedToast"));
	}

	async function handleDeleteProfile(profile: ProviderProfile) {
		const ok = await confirmAction({
			title: $_("settings.providers.deleteTitle"),
			message: $_("settings.providers.deleteMsg", { values: { name: profile.name } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		try {
			await store.deleteProfile(profile.id);
			toasts.success($_("settings.providers.deletedToast"));
		} catch {
			// error toast handled by IPC client
		}
	}

	function handleBudgetChange(patch: { dailyUsd?: number | null; monthlyUsd?: number | null }) {
		void store.setBudgetLimits(patch).catch(() => {});
	}

	function handlePluginToggle(id: CorePluginId, checked: boolean) {
		void store.setPluginEnabled(id, checked).catch(() => {});
	}
</script>

<div class="settings">
	<nav class="side" aria-label={$_("uiPolish.settingsNavAria")}>
		<ul>
			{#each navItems as item (item.id)}
				<li>
					<button
						type="button"
						class:on={active === item.id}
						aria-current={active === item.id ? "location" : undefined}
						onclick={() => jumpTo(item.id)}
					>
						<item.icon />{item.label}
					</button>
				</li>
			{/each}
		</ul>
	</nav>

	<div class="body">
		<div class="inner">
			{#if editing}
				<ProviderEditor
					profile={editing.mode === "edit" ? editing.profile : null}
					defaultWhenNew={$settings.providers.length === 0}
					onsave={handleSaveProfile}
					oncancel={() => (editing = null)}
				/>
			{:else}
				<section id="settings-providers" class="block">
					<Section title={$_("settings.providers.title")} lead={$_("settings.providers.lead")}>
						{#snippet actions()}
							<Button size="sm" variant="primary" onclick={() => (editing = { mode: "new" })}>
								{#snippet icon()}<Plus />{/snippet}
								{$_("settings.providers.add")}
							</Button>
						{/snippet}
						{#if $settings.providers.length}
							<Group>
								{#each $settings.providers as profile (profile.id)}
									<Row
										label={profile.name}
										desc={`${providerLabel(profile.provider)} · ${profile.model}`}
									>
										{#if profile.isDefault}<Badge tone="accent">{$_("common.default")}</Badge>{/if}
										{#if !profile.keySaved && !isKeylessLocalProfile(profile.provider, profile.baseUrl)}
											<Badge tone="warning"><KeyRound /> {$_("settings.providers.noKey")}</Badge>
										{/if}
										<IconButton
											size="sm"
											label={$_("common.edit")}
											onclick={() => (editing = { mode: "edit", profile })}
										>
											<Pencil />
										</IconButton>
										<IconButton
											size="sm"
											variant="danger"
											label={$_("common.delete")}
											onclick={() => handleDeleteProfile(profile)}
										>
											<Trash2 />
										</IconButton>
									</Row>
								{/each}
							</Group>
						{:else}
							<Group flush>
								<EmptyState
									title={$_("settings.providers.emptyTitle")}
									description={$_("settings.providers.emptyDesc")}
								>
									{#snippet icon()}<KeyRound />{/snippet}
								</EmptyState>
							</Group>
						{/if}
					</Section>
				</section>

				<section id="settings-library" class="block">
					<Section title={$_("settings.library.title")} lead={$_("settings.library.lead")}>
						<Group>
							<Row label={$_("settings.library.importLabel")} desc={$_("settings.library.importDesc")} nowrap>
								<ImportButton />
							</Row>
						</Group>
					</Section>
				</section>

				<section id="settings-budget" class="block">
					<Section title={$_("settings.budget.title")} lead={$_("settings.budget.lead")}>
						<Group title={$_("settings.budget.limits")}>
							<Row label={$_("settings.budget.dailyLimit")} desc={$_("settings.budget.dailyLimitDesc")}>
								<Input
									class="limit-input"
									type="number"
									min="0"
									step="0.5"
									aria-label={$_("settings.budget.dailyLimit")}
									placeholder={$_("settings.budget.noLimit")}
									value={$settings.budget.dailyUsd ?? ""}
									onchange={(e) => handleBudgetChange({ dailyUsd: parseBudgetInput(e.currentTarget.value) })}
								/>
							</Row>
							<Row label={$_("settings.budget.monthlyLimit")} desc={$_("settings.budget.monthlyLimitDesc")}>
								<Input
									class="limit-input"
									type="number"
									min="0"
									step="1"
									aria-label={$_("settings.budget.monthlyLimit")}
									placeholder={$_("settings.budget.noLimit")}
									value={$settings.budget.monthlyUsd ?? ""}
									onchange={(e) => handleBudgetChange({ monthlyUsd: parseBudgetInput(e.currentTarget.value) })}
								/>
							</Row>
						</Group>
					</Section>
				</section>

				<section id="settings-plugins" class="block">
					<Section title={$_("settings.plugins.title")} lead={$_("settings.plugins.lead")}>
						<Group title={$_("settings.plugins.coreGroup")}>
							{#each $settings.plugins as plugin (plugin.id)}
								{@const meta = pluginText[plugin.id]}
								<Row label={meta.name} desc={meta.desc} nowrap>
									{#if plugin.paid}<Badge tone="neutral">{$_("settings.plugins.paidBadge")}</Badge>{/if}
									<Switch
										checked={plugin.enabled}
										label={meta.name}
										hideLabel
										onchange={(checked) => handlePluginToggle(plugin.id, checked)}
									/>
								</Row>
							{/each}
						</Group>
					</Section>
				</section>
			{/if}
		</div>
	</div>
</div>

<Toasts />
<ConfirmHost />

<style>
	.settings {
		display: grid;
		grid-template-columns: 260px minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
	}
	.side {
		padding: var(--space-3);
		border-right: 1px solid var(--border);
		background: var(--bg);
		overflow: auto;
	}
	.side ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.side button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 30px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		cursor: pointer;
	}
	.side button > :global(svg) {
		width: 16px;
		height: 16px;
	}
	.side button:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.side button.on {
		background: var(--accent-soft);
		color: var(--text);
		font-weight: 600;
	}
	.side button.on > :global(svg) {
		color: var(--accent);
	}
	.body {
		overflow: auto;
		background: var(--surface-2);
	}
	.inner {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		max-width: var(--page-narrow);
		margin: 0 auto;
		padding: var(--space-8) var(--space-6);
	}
	.block :global(.limit-input) {
		width: 140px;
	}
	@media (max-width: 720px) {
		.settings {
			grid-template-columns: minmax(0, 1fr);
			grid-template-rows: auto minmax(0, 1fr);
		}
		.side {
			border-right: none;
			border-bottom: 1px solid var(--border);
		}
		.side ul {
			display: flex;
			gap: var(--space-1);
		}
		.side button {
			width: auto;
		}
	}
</style>
