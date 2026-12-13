import { writable, type Readable } from "svelte/store";

export interface ProviderProfile {
	id: string;
	name: string;
	provider: string;
	isDefault: boolean;
	verified: boolean;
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
}

export interface SettingsRepository {
	readonly state: Readable<SettingsState>;
	setBudgetLimits(patch: Partial<BudgetLimits>): void;
	setPluginEnabled(id: CorePluginId, enabled: boolean): void;
	reset(): void;
}

function createInitialState(initial?: Partial<SettingsState>): SettingsState {
	return {
		providers: initial?.providers ? initial.providers.map((p) => ({ ...p })) : [],
		budget: {
			dailyUsd: initial?.budget?.dailyUsd ?? null,
			monthlyUsd: initial?.budget?.monthlyUsd ?? null,
		},
		plugins: initial?.plugins
			? initial.plugins.map((p) => ({ ...p }))
			: [
					{ id: "phone", paid: true, enabled: false },
					{ id: "memory", paid: true, enabled: false },
					{ id: "schedule", paid: false, enabled: false },
				],
	};
}

export function createSettingsStore(initial?: Partial<SettingsState>): SettingsRepository {
	const store = writable<SettingsState>(createInitialState(initial));

	return {
		state: { subscribe: store.subscribe },
		setBudgetLimits(patch) {
			store.update((current) => ({
				...current,
				budget: {
					dailyUsd: patch.dailyUsd !== undefined ? patch.dailyUsd : current.budget.dailyUsd,
					monthlyUsd: patch.monthlyUsd !== undefined ? patch.monthlyUsd : current.budget.monthlyUsd,
				},
			}));
		},
		setPluginEnabled(id, enabled) {
			store.update((current) => ({
				...current,
				plugins: current.plugins.map((plugin) => (plugin.id === id ? { ...plugin, enabled } : plugin)),
			}));
		},
		reset() {
			store.set(createInitialState(initial));
		},
	};
}

export const settingsStore = createSettingsStore();
