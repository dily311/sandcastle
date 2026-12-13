<script lang="ts">
	import { onMount } from "svelte";
	import { get } from "svelte/store";
	import { _ } from "svelte-i18n";
	import { ChevronLeft, FileJson, KeyRound } from "@lucide/svelte";
	import { drops, extOf } from "$/app/drop.svelte";
	import { nav } from "$/app/nav.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Badge, Button, Field, IconButton, Input, Select, Spinner, Switch } from "$shared/ui";
	import ModelPicker from "./ModelPicker.svelte";
	import { apiLists, findProvider, firstModel, isKeylessLocalProfile } from "./providers";
	import { settingsStore, type ProviderProfile, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
		editId: string;
		onback: () => void;
		onsaved?: (savedId: string) => void;
		managedNav?: boolean;
	}

	let { store = settingsStore, editId, onback, onsaved, managedNav = false }: Props = $props();

	const isNew = $derived(editId === "new");

	let loaded = $state(false);
	let id = $state<string | null>(null);
	let providerId = $state(apiLists[0].provider);
	let name = $state(apiLists[0].label);
	let baseUrl = $state(apiLists[0].baseUrl);
	let model = $state(firstModel(apiLists[0]));
	let isDefault = $state(false);
	let customModels = $state<string[]>([]);
	let key = $state("");
	let hasKey = $state(false);
	let saving = $state(false);

	// Vertex AI: service-account JSON + location + project_id -> write-only credential JSON
	let saFile = $state<{ name: string; text: string; email: string } | null>(null);
	let location = $state("global");
	let projectId = $state("");
	const LOCATIONS = ["global", "us-central1", "us-east5", "europe-west1", "europe-west4", "asia-northeast1", "asia-northeast3"];

	let initial = $state("");
	const snapshot = () =>
		JSON.stringify([providerId, name, baseUrl, model, isDefault, key, saFile?.text ?? "", location, projectId]);
	const dirty = $derived(loaded && snapshot() !== initial);

	const provider = $derived(findProvider(providerId) ?? apiLists.find((p) => p.provider === providerId));
	const vertex = $derived(provider?.formatType === "vertexai");
	const keyOptional = $derived(!!provider?.keyOptional || isKeylessLocalProfile(providerId, provider?.formatType, baseUrl));

	const pickerProfile = $derived({
		id: id ?? undefined,
		provider: providerId,
		model: model || undefined,
		customModels,
	});

	const providerOptions = $derived.by(() => {
		const opts = apiLists.map((p) => ({ value: p.provider, label: p.label }));
		if (providerId && !opts.some((o) => o.value === providerId)) {
			opts.push({ value: providerId, label: providerId });
		}
		return opts;
	});

	function readCustomModels(meta: Record<string, unknown> | undefined): string[] {
		const raw = meta?.customModels;
		return Array.isArray(raw) ? raw.filter((v): v is string => typeof v === "string" && v.trim().length > 0) : [];
	}

	function readFileText(file: File): Promise<string> {
		if (typeof file.text === "function") return file.text();
		return new Promise<string>((resolve, reject) => {
			const reader = new FileReader();
			reader.onload = () => resolve(String(reader.result ?? ""));
			reader.onerror = () => reject(reader.error ?? new Error("Failed to read file"));
			reader.readAsText(file);
		});
	}

	onMount(() => {
		const state = get(store.state);
		if (!isNew) {
			const a = state.providers.find((x) => x.id === editId);
			if (!a) {
				back(true);
				return;
			}
			const matched = findProvider(a.provider);
			id = a.id;
			providerId = matched?.provider ?? a.provider;
			name = a.name;
			baseUrl = a.baseUrl ?? "";
			model = a.model || firstModel(matched);
			isDefault = a.isDefault;
			customModels = readCustomModels(a.meta);
			hasKey = a.keySaved;
		} else {
			isDefault = state.providers.length === 0;
		}
		initial = snapshot();
		loaded = true;
	});

	$effect(() => {
		if (!managedNav || !dirty) return;
		return nav.setGuard(() =>
			confirmAction({
				title: $_("settings.more3.unsavedTitle"),
				message: $_("settings.more3.discardApiMsg"),
				confirmLabel: $_("settings.more3.discardBtn"),
			}),
		);
	});

	async function back(force = false) {
		if (!force && dirty && !managedNav) {
			const ok = await confirmAction({
				title: $_("settings.more3.unsavedTitle"),
				message: $_("settings.more3.discardApiMsg"),
				confirmLabel: $_("settings.more3.discardBtn"),
			});
			if (!ok) return;
		}
		if (force) nav.clearGuard();
		onback();
	}

	function changeProvider(next: string) {
		const p = apiLists.find((x) => x.provider === next);
		if (!p) return;
		const prev = provider;
		if (!name || name === prev?.label) name = p.label;
		providerId = p.provider;
		baseUrl = p.baseUrl;
		model = firstModel(p);
		saFile = null;
	}

	let fileInput: HTMLInputElement | undefined = $state();
	$effect(() => {
		if (!vertex) return;
		return drops.register({
			label: $_("settings.more3.dropSaLabel"),
			hint: $_("settings.more3.dropSaHint"),
			accept: (f) => extOf(f) === "json",
			ondrop: ([file]) => importServiceAccount(file),
		});
	});
	function pickServiceAccount(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = "";
		if (file) void importServiceAccount(file);
	}

	async function importServiceAccount(file: File) {
		try {
			const text = await readFileText(file);
			const j = JSON.parse(text);
			if (j.type !== "service_account" || !j.client_email || !j.private_key) {
				throw new Error($_("settings.more3.invalidSaFile"));
			}
			saFile = { name: file.name, text, email: j.client_email };
			if (j.project_id) projectId = j.project_id;
			toasts.success($_("settings.more3.saLoadedToast"));
		} catch (err) {
			toasts.error(err instanceof SyntaxError ? $_("settings.more3.invalidJson") : String((err as Error).message ?? err));
		}
	}

	function credential(): string | null {
		if (!vertex) return key.length > 0 ? key : null;
		if (!saFile) return null;
		return JSON.stringify({ service_account: saFile.text, location, project_id: projectId.trim() });
	}

	const vertexNeedsFile = $derived(vertex && !saFile && (!hasKey || isNew));
	const canSave = $derived(
		!saving &&
			!!provider &&
			model.trim().length > 0 &&
			(!vertex || (!vertexNeedsFile && (!saFile || !!projectId.trim()))),
	);

	function currentSavedProfile(): ProviderProfile | undefined {
		if (!id) return undefined;
		return get(store.state).providers.find((x) => x.id === id);
	}

	async function save() {
		if (!provider || !canSave) return;
		saving = true;
		const existing = currentSavedProfile();
		const cred = credential();
		const nextMeta: Record<string, unknown> = {
			...(existing?.meta ?? {}),
			...(customModels.length ? { customModels } : {}),
		};
		try {
			const saved = await store.saveProfile(
				{
					id: id ?? undefined,
					name: name.trim() || provider.label,
					provider: provider.provider,
					baseUrl: baseUrl.trim() || null,
					model: model.trim(),
					isDefault,
					meta: nextMeta,
				},
				cred,
			);
			const wasNew = isNew;
			id = saved.id;
			hasKey = saved.keySaved;
			key = "";
			saFile = null;
			initial = snapshot();
			nav.clearGuard();
			if (wasNew && id) onsaved?.(id);
			toasts.success($_("settings.more3.savedToast"));
		} catch {
			// error toast handled by IPC client
		} finally {
			saving = false;
		}
	}

	async function removeKey() {
		const existing = currentSavedProfile();
		if (!existing) return;
		try {
			const updated = await store.saveProfile(
				{
					id: existing.id,
					name: existing.name,
					provider: existing.provider,
					baseUrl: existing.baseUrl,
					model: existing.model,
					isDefault: existing.isDefault,
					meta: existing.meta,
				},
				"",
			);
			hasKey = updated.keySaved;
			projectId = "";
			toasts.success($_("settings.more3.keyDeletedToast"));
		} catch {
			// error toast handled by IPC client
		}
	}
</script>

{#if !loaded}
	<div class="center"><Spinner /></div>
{:else}
	<div class="crumb">
		<IconButton label={$_("settings.more3.backToApiAria")} size="sm" onclick={() => void back()}><ChevronLeft /></IconButton>
		<span>{$_("settings.more3.apiKeysLabel")}</span>
	</div>
	<header class="head">
		<h1>{isNew ? $_("settings.more3.addConn") : name || $_("settings.more3.editConn")}</h1>
		<div class="btns">
			{#if dirty}<span class="dirty">{$_("settings.more3.dirty")}</span>{/if}
			<Button variant="ghost" onclick={() => void back()}>{dirty ? $_("common.cancel") : $_("common.close")}</Button>
			<Button variant="primary" loading={saving} disabled={!canSave || (!!id && !dirty)} onclick={save}>{$_("common.save")}</Button>
		</div>
	</header>
	<p class="lead">{$_("settings.more3.apiKeyLead")}</p>

	<div class="card form">
		<div class="two">
			<Field label={$_("settings.more3.provider")} for="api-provider">
				<Select
					id="api-provider"
					value={providerId}
					options={providerOptions}
					disabled={!!id}
					onchange={(e) => changeProvider(e.currentTarget.value)}
				/>
			</Field>
			<Field label={$_("settings.more3.name")} for="api-name">
				<Input id="api-name" bind:value={name} placeholder={provider?.label} />
			</Field>
		</div>
		<Field label={$_("settings.more2.modelDefault")}>
			<ModelPicker
				profile={pickerProfile}
				value={model || null}
				label={$_("settings.more2.modelDefault")}
				onchange={(m) => (model = m ?? "")}
				oncustomadd={(m) => {
					if (!customModels.includes(m)) customModels = [...customModels, m];
				}}
			/>
		</Field>
		<Switch bind:checked={isDefault} label={$_("settings.providers.setDefault")} />
	</div>

	{#if vertex}
		<h2>{$_("settings.more3.serviceAccount")}</h2>
		<div class="card form">
			<div class="sa">
				<span class="sa-icon"><FileJson /></span>
				<div class="sa-txt">
					{#if saFile}
						<b>{saFile.name}</b><small>{saFile.email}</small>
					{:else if hasKey}
						<b>{projectId || $_("settings.more3.savedSaExists")}</b>
						<small>{$_("settings.more3.saReloadHint")}</small>
					{:else}
						<b>{$_("settings.more3.noKeyFile")}</b><small>{$_("settings.more3.saConsoleHint")}</small>
					{/if}
				</div>
				{#if hasKey && !saFile}<Button variant="ghost" onclick={removeKey}>{$_("common.delete")}</Button>{/if}
				<Button variant={saFile || hasKey ? "secondary" : "primary"} onclick={() => fileInput?.click()}>
					{$_("settings.more3.loadJsonBtn")}
				</Button>
				<input bind:this={fileInput} type="file" accept=".json,application/json" hidden onchange={pickServiceAccount} />
			</div>
			<div class="two">
				<Field
					label={$_("settings.more3.locationLabel")}
					for="vertex-location"
					hint={hasKey && !saFile ? $_("settings.more3.saReloadHint") : $_("settings.more3.locationGlobalHint")}
				>
					<Select
						id="vertex-location"
						value={location}
						options={LOCATIONS.map((l) => ({ value: l, label: l }))}
						disabled={hasKey && !saFile}
						onchange={(e) => (location = e.currentTarget.value)}
					/>
				</Field>
				<Field
					label={$_("settings.more3.projectIdLabel")}
					for="vertex-project"
					hint={hasKey && !saFile ? $_("settings.more3.projectIdSavedHint") : $_("settings.more3.projectIdAutoHint")}
				>
					<Input id="vertex-project" bind:value={projectId} placeholder="my-project-123" readonly={hasKey && !saFile} />
				</Field>
			</div>
		</div>
	{:else}
		<h2>{$_("settings.more3.authHeading")}</h2>
		<div class="card form">
			<Field
				label={$_("settings.more3.apiKeysLabel")}
				for="api-key"
				hint={id ? (hasKey ? $_("settings.more3.keySavedHint") : $_("settings.more3.keyMissingHint")) : undefined}
			>
				<div class="inline">
					<Input
						id="api-key"
						type="password"
						bind:value={key}
						placeholder={hasKey ? "••••••••" : $_("settings.more3.pasteKeyPlaceholder")}
						autocomplete="off"
					>
						{#snippet leading()}<KeyRound />{/snippet}
					</Input>
					{#if hasKey}<Button variant="ghost" onclick={removeKey}>{$_("settings.more3.deleteKeyBtn")}</Button>{/if}
				</div>
			</Field>
			<Field label={$_("settings.more3.baseUrlLabel")} for="api-base-url" hint={$_("settings.more3.baseUrlHint")}>
				<Input id="api-base-url" bind:value={baseUrl} placeholder={keyOptional ? "http://localhost:11434/v1" : "https://"} />
			</Field>
		</div>
	{/if}
	{#if id && !hasKey && !keyOptional}
		<p class="warn"><Badge tone="warning"><KeyRound /> {$_("settings.apiSec.noKey")}</Badge> {$_("settings.more3.needKeyWarn")}</p>
	{/if}
{/if}

<style>
	.center {
		display: grid;
		place-items: center;
		padding: var(--space-8);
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
	.dirty {
		font-size: var(--text-sm);
		color: var(--accent-text);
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
	.sa {
		display: flex;
		align-items: center;
		gap: var(--space-3);
	}
	.sa-icon {
		display: grid;
		place-items: center;
		width: 40px;
		height: 40px;
		flex: none;
		border-radius: var(--radius-md);
		background: var(--surface);
		color: var(--text-muted);
	}
	.sa-txt {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		font-size: var(--text-sm);
	}
	.sa-txt small {
		color: var(--text-muted);
		font-size: var(--text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.warn {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-top: var(--space-3);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	@media (max-width: 640px) {
		.two {
			grid-template-columns: 1fr;
		}
	}
</style>
