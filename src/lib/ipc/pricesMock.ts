import type { CatalogModelV1_Serialize as CatalogModel, IpcErrorV1, ModelPriceV1_Serialize as ModelPrice, ProviderProfileV1_Serialize as Profile, commands } from "$/lib/bindings";

type PriceCommands = Pick<typeof commands, "providerModelCatalogV1" | "providerModelPriceV1" | "providerSetModelPriceV1" | "providerDeleteProfileV1">;

const price = (input: number, output: number): ModelPrice => ({ input, output, cacheRead: null, cacheWrite: null, long: null });
const model = (id: string, source: CatalogModel["source"], known: ModelPrice | null, contextTokens = 200_000): CatalogModel => ({
	id,
	contextTokens,
	maxOutputTokens: 32_000,
	price: known,
	source,
});

/** One model of every kind: known to the app, priced by the provider, and priced by nobody. */
const listed = [
	model("mock/known", "built_in", price(500_000, 3_000_000)),
	model("mock/offered", "offered", price(100_000, 500_000), 1_000_000),
	model("mock/unknown", "unknown", null, 32_000),
];

export function createPricesMockHandlers(
	requireStoryReady: () => void,
	profiles: { getProfile: (id: string) => Profile | undefined; removeProfile: (id: string) => void },
): PriceCommands {
	const saved = new Map<string, ModelPrice>();
	const profile = (id: string) => {
		requireStoryReady();
		const found = profiles.getProfile(id);
		if (!found) throw { code: "PROVIDER_PROFILE_NOT_FOUND", message: "PROVIDER_PROFILE_NOT_FOUND", retryable: false } satisfies IpcErrorV1;
		return found;
	};
	const describe = (id: string, known: CatalogModel): CatalogModel => {
		const mine = saved.get(`${id} ${known.id}`);
		return structuredClone(mine ? { ...known, price: mine, source: "saved" } : known);
	};
	return {
		providerModelCatalogV1: async id => {
			const found = profile(id);
			if (found.providerKind === "fake") return [model("fake-v1", "built_in", price(0, 0))];
			if (!found.hasSecret) throw { code: "SECRET_MISSING", message: "SECRET_MISSING", retryable: false } satisfies IpcErrorV1;
			const added = [...saved.keys()].filter(key => key.startsWith(`${id} `)).map(key => key.slice(id.length + 1)).filter(name => !listed.some(m => m.id === name));
			return [...added.map(name => ({ ...model(name, "unknown", null), contextTokens: null, maxOutputTokens: null })), ...listed].map(m => describe(id, m));
		},
		providerModelPriceV1: async (id, name) => {
			const fake = profile(id).providerKind === "fake";
			return describe(id, listed.find(m => m.id === name && m.source === "built_in") ?? model(name, fake ? "built_in" : "unknown", fake ? price(0, 0) : null));
		},
		providerSetModelPriceV1: async (id, name, next) => {
			profile(id);
			if (next) saved.set(`${id} ${name}`, { ...price(next.input, next.output), ...next, cacheRead: next.cacheRead ?? null, cacheWrite: next.cacheWrite ?? null, long: null });
			else saved.delete(`${id} ${name}`);
			return describe(id, model(name, "unknown", null));
		},
		providerDeleteProfileV1: async id => {
			profile(id);
			profiles.removeProfile(id);
			return { deleted: true, disabledDueToHistory: false };
		},
	};
}
