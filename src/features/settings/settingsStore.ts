import { get, writable, type Readable } from "svelte/store";
import type {
	BudgetLimits_Serialize,
	PluginSetting,
	ProviderProfile_Deserialize,
	ProviderProfile_Serialize,
} from "$/ipc/bindings";
import {
	createIpcMemoryBackfillBackend,
	createIpcMemoryProfileBackend,
	createIpcPromptsBackend,
	type BackfillEstimateRow,
	type MemoryBackfillBackend,
	type MemoryProfileBackend,
	type PromptEntry,
	type PromptsBackend,
} from "./memorySettings";
import { call, commands } from "$shared/ipc/client";

export interface ProviderProfile {
	id: string;
	name: string;
	provider: string;
	baseUrl: string | null;
	model: string;
	isDefault: boolean;
	meta: Record<string, unknown>;
	keySaved: boolean;
}

export interface SaveProfileInput {
	id?: string;
	name: string;
	provider: string;
	baseUrl?: string | null;
	model: string;
	isDefault: boolean;
	meta?: Record<string, unknown>;
}

export interface BudgetLimits {
	dailyUsd: number | null;
	monthlyUsd: number | null;
}

export type CorePluginId = "phone" | "memory" | "schedule";

export interface CorePlugin {
	id: CorePluginId;
	paid: boolean;
	enabled: boolean;
}

export interface SettingsState {
	providers: ProviderProfile[];
	budget: BudgetLimits;
	plugins: CorePlugin[];
	memoryProfile: string | null;
	prompts: PromptEntry[];
}

export interface SettingsStoreDeps {
	memoryProfile?: MemoryProfileBackend;
	prompts?: PromptsBackend;
	backfill?: MemoryBackfillBackend;
}

export interface SettingsRepository {
	readonly state: Readable<SettingsState>;
	load(): Promise<void>;
	saveProfile(input: SaveProfileInput, apiKey: string | null): Promise<ProviderProfile>;
	deleteProfile(id: string): Promise<void>;
	setBudgetLimits(patch: Partial<BudgetLimits>): Promise<void>;
	setPluginEnabled(id: CorePluginId, enabled: boolean): Promise<void>;
	setMemoryProfile(profile: string): Promise<void>;
	loadPrompts(): Promise<PromptEntry[]>;
	setPromptOverride(key: string, value: string): Promise<void>;
	resetPromptOverride(key: string): Promise<void>;
	estimateMemoryBackfill(): Promise<BackfillEstimateRow[]>;
	runMemoryBackfill(rows: BackfillEstimateRow[]): Promise<void>;
	reset(): void;
}

const CORE_PLUGINS: readonly Omit<CorePlugin, "enabled">[] = [
	{ id: "phone", paid: true },
	{ id: "memory", paid: true },
	{ id: "schedule", paid: false },
];

const FORBIDDEN_META_KEYS = ["apikey", "secret", "password", "token", "credential", "authorization"];

function isForbiddenMetaKey(key: string): boolean {
	const normalized = key.toLowerCase().replace(/[_\-\s]/g, "");
	return FORBIDDEN_META_KEYS.some((needle) => normalized.includes(needle));
}

function sanitizeMeta(raw: unknown): Record<string, unknown> {
	if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
	const out: Record<string, unknown> = {};
	for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
		if (!isForbiddenMetaKey(k)) out[k] = v;
	}
	return out;
}

function fromBindingProfile(raw: ProviderProfile_Serialize): ProviderProfile {
	const meta = sanitizeMeta(raw.meta);
	return {
		id: raw.id,
		name: raw.name,
		provider: raw.provider,
		baseUrl: raw.baseUrl ?? null,
		model: raw.model,
		isDefault: raw.isDefault,
		meta,
		keySaved: meta.keySaved === true,
	};
}

function sortProfiles(list: ProviderProfile[]): ProviderProfile[] {
	return [...list].sort((a, b) => {
		if (a.isDefault !== b.isDefault) return a.isDefault ? -1 : 1;
		const byName = a.name.localeCompare(b.name);
		if (byName !== 0) return byName;
		return a.id.localeCompare(b.id);
	});
}

function mergePlugins(rows: PluginSetting[]): CorePlugin[] {
	const byId = new Map(rows.map((r) => [r.id, r.enabled]));
	return CORE_PLUGINS.map((meta) => ({
		...meta,
		enabled: byId.get(meta.id) ?? false,
	}));
}

function generateProfileId(): string {
	if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
		return crypto.randomUUID();
	}
	return `profile-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function createInitialState(initial?: Partial<SettingsState>): SettingsState {
	return {
		providers: initial?.providers ? sortProfiles(initial.providers.map((p) => ({ ...p, meta: { ...p.meta } }))) : [],
		budget: {
			dailyUsd: initial?.budget?.dailyUsd ?? null,
			monthlyUsd: initial?.budget?.monthlyUsd ?? null,
		},
		plugins: initial?.plugins
			? initial.plugins.map((p) => ({ ...p }))
			: CORE_PLUGINS.map((p) => ({ ...p, enabled: false })),
		memoryProfile: initial?.memoryProfile ?? null,
		prompts: initial?.prompts ? initial.prompts.map((p) => ({ ...p })) : [],
	};
}

function buildSavedProfile(
	current: SettingsState,
	input: SaveProfileInput,
	apiKey: string | null,
): { profile: ProviderProfile; payload: ProviderProfile_Deserialize } {
	const id = input.id?.trim() || generateProfileId();
	const existing = current.providers.find((p) => p.id === id);
	const nextKeySaved = apiKey === null ? (existing?.keySaved ?? false) : apiKey.length > 0;
	const baseMeta = sanitizeMeta(input.meta ?? existing?.meta);
	const meta: Record<string, unknown> = { ...baseMeta, keySaved: nextKeySaved };
	const baseUrl = input.baseUrl?.trim() ? input.baseUrl.trim() : null;
	const profile: ProviderProfile = {
		id,
		name: input.name.trim(),
		provider: input.provider.trim(),
		baseUrl,
		model: input.model.trim(),
		isDefault: input.isDefault,
		meta,
		keySaved: nextKeySaved,
	};
	const payload: ProviderProfile_Deserialize = {
		id: profile.id,
		name: profile.name,
		provider: profile.provider,
		baseUrl: profile.baseUrl,
		model: profile.model,
		isDefault: profile.isDefault,
		meta: profile.meta,
	};
	return { profile, payload };
}

function upsertProfile(list: ProviderProfile[], saved: ProviderProfile): ProviderProfile[] {
	const others = list
		.filter((p) => p.id !== saved.id)
		.map((p) => (saved.isDefault && p.isDefault ? { ...p, isDefault: false } : p));
	return sortProfiles([...others, saved]);
}

export function createIpcSettingsStore(
	initial?: Partial<SettingsState>,
	deps?: SettingsStoreDeps,
): SettingsRepository {
	const store = writable<SettingsState>(createInitialState(initial));
	const memoryProfileBackend = deps?.memoryProfile ?? createIpcMemoryProfileBackend();
	const promptsBackend = deps?.prompts ?? createIpcPromptsBackend();
	const backfillBackend = deps?.backfill ?? createIpcMemoryBackfillBackend();

	return {
		state: { subscribe: store.subscribe },
		async load() {
			const [profiles, budget, plugins, memoryProfile] = await call(
				Promise.all([
					commands.listProfiles(),
					commands.getBudgetLimits(),
					commands.listPlugins(),
					memoryProfileBackend.getMemoryProfile().catch(() => null),
				]),
			);
			const nextBudget: BudgetLimits_Serialize = budget;
			const current = get(store);
			store.set({
				providers: sortProfiles(profiles.map(fromBindingProfile)),
				budget: {
					dailyUsd: nextBudget.dailyUsd ?? null,
					monthlyUsd: nextBudget.monthlyUsd ?? null,
				},
				plugins: mergePlugins(plugins),
				memoryProfile: memoryProfile ?? current.memoryProfile,
				prompts: current.prompts,
			});
		},
		async saveProfile(input, apiKey) {
			const current = get(store);
			const { profile, payload } = buildSavedProfile(current, input, apiKey);
			await call(commands.saveProfile(payload, apiKey));
			store.update((state) => ({
				...state,
				providers: upsertProfile(state.providers, profile),
			}));
			return profile;
		},
		async deleteProfile(id) {
			await call(commands.deleteProfile(id));
			store.update((state) => ({
				...state,
				providers: state.providers.filter((p) => p.id !== id),
				memoryProfile: state.memoryProfile === id ? null : state.memoryProfile,
			}));
		},
		async setBudgetLimits(patch) {
			const current = get(store).budget;
			const next: BudgetLimits = {
				dailyUsd: patch.dailyUsd !== undefined ? patch.dailyUsd : current.dailyUsd,
				monthlyUsd: patch.monthlyUsd !== undefined ? patch.monthlyUsd : current.monthlyUsd,
			};
			await call(commands.setBudgetLimits(next));
			store.update((state) => ({
				...state,
				budget: next,
			}));
		},
		async setPluginEnabled(id, enabled) {
			await call(commands.setPluginEnabled(id, enabled));
			store.update((state) => ({
				...state,
				plugins: state.plugins.map((plugin) => (plugin.id === id ? { ...plugin, enabled } : plugin)),
			}));
		},
		async setMemoryProfile(profile) {
			await memoryProfileBackend.setMemoryProfile(profile);
			store.update((state) => ({
				...state,
				memoryProfile: profile,
			}));
		},
		async loadPrompts() {
			const prompts = await promptsBackend.listPrompts();
			store.update((state) => ({
				...state,
				prompts: prompts.map((p) => ({ ...p })),
			}));
			return prompts;
		},
		async setPromptOverride(key, value) {
			await promptsBackend.setPromptOverride(key, value);
			store.update((state) => ({
				...state,
				prompts: state.prompts.map((p) => (p.key === key ? { ...p, value, overridden: true } : p)),
			}));
		},
		async resetPromptOverride(key) {
			await promptsBackend.resetPromptOverride(key);
			const prompts = await promptsBackend.listPrompts();
			store.update((state) => ({
				...state,
				prompts: prompts.map((p) => ({ ...p })),
			}));
		},
		async estimateMemoryBackfill() {
			const hasStories = await backfillBackend.hasStories();
			if (!hasStories) return [];
			return await backfillBackend.estimate();
		},
		async runMemoryBackfill(rows) {
			if (rows.length === 0) return;
			await backfillBackend.run(rows);
		},
		reset() {
			store.set(createInitialState(initial));
		},
	};
}

export function createFakeSettingsStore(
	initial?: Partial<SettingsState>,
	deps?: SettingsStoreDeps,
): SettingsRepository {
	const store = writable<SettingsState>(createInitialState(initial));
	const defaultPromptValues = new Map((initial?.prompts ?? []).map((p) => [p.key, p.value]));

	return {
		state: { subscribe: store.subscribe },
		async load() {},
		async saveProfile(input, apiKey) {
			const current = get(store);
			const { profile } = buildSavedProfile(current, input, apiKey);
			store.update((state) => ({
				...state,
				providers: upsertProfile(state.providers, profile),
			}));
			return profile;
		},
		async deleteProfile(id) {
			store.update((state) => ({
				...state,
				providers: state.providers.filter((p) => p.id !== id),
				memoryProfile: state.memoryProfile === id ? null : state.memoryProfile,
			}));
		},
		async setBudgetLimits(patch) {
			store.update((current) => ({
				...current,
				budget: {
					dailyUsd: patch.dailyUsd !== undefined ? patch.dailyUsd : current.budget.dailyUsd,
					monthlyUsd: patch.monthlyUsd !== undefined ? patch.monthlyUsd : current.budget.monthlyUsd,
				},
			}));
		},
		async setPluginEnabled(id, enabled) {
			store.update((current) => ({
				...current,
				plugins: current.plugins.map((plugin) => (plugin.id === id ? { ...plugin, enabled } : plugin)),
			}));
		},
		async setMemoryProfile(profile) {
			if (deps?.memoryProfile) {
				await deps.memoryProfile.setMemoryProfile(profile);
			}
			store.update((current) => ({
				...current,
				memoryProfile: profile,
			}));
		},
		async loadPrompts() {
			if (deps?.prompts) {
				const prompts = await deps.prompts.listPrompts();
				store.update((current) => ({ ...current, prompts: prompts.map((p) => ({ ...p })) }));
				return prompts;
			}
			return get(store).prompts.map((p) => ({ ...p }));
		},
		async setPromptOverride(key, value) {
			if (deps?.prompts) {
				await deps.prompts.setPromptOverride(key, value);
			}
			store.update((current) => ({
				...current,
				prompts: current.prompts.map((p) => (p.key === key ? { ...p, value, overridden: true } : p)),
			}));
		},
		async resetPromptOverride(key) {
			if (deps?.prompts) {
				await deps.prompts.resetPromptOverride(key);
				const prompts = await deps.prompts.listPrompts();
				store.update((current) => ({ ...current, prompts: prompts.map((p) => ({ ...p })) }));
				return;
			}
			store.update((current) => ({
				...current,
				prompts: current.prompts.map((p) =>
					p.key === key ? { ...p, value: defaultPromptValues.get(key) ?? p.value, overridden: false } : p,
				),
			}));
		},
		async estimateMemoryBackfill() {
			if (!deps?.backfill) return [];
			const hasStories = await deps.backfill.hasStories();
			if (!hasStories) return [];
			return await deps.backfill.estimate();
		},
		async runMemoryBackfill(rows) {
			if (rows.length === 0 || !deps?.backfill) return;
			await deps.backfill.run(rows);
		},
		reset() {
			store.set(createInitialState(initial));
		},
	};
}

export const settingsStore = createIpcSettingsStore();
