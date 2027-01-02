import type { TextKey } from "$/i18n/index.svelte";
import type {
	CatalogModelV1_Serialize as CatalogModel,
	ModelPriceV1_Deserialize as ModelPrice,
	ProviderApiKeyV1 as ApiKey,
	ProviderProfileV1_Serialize as Profile,
	UpsertProviderProfileInputV1_Deserialize as ProfileInput,
	commands as Commands,
} from "$/lib/bindings";
import { CONTEXT, OUTPUT, type Service } from "./services";

/** Display name for an API key without repeating status badges. */
export function keyLabel(key: Pick<ApiKey, "label">, index: number, translate: (k: TextKey, v?: Record<string, string>) => string): string {
	const trimmed = key.label.trim();
	if (trimmed) return trimmed;
	return index === 0 ? translate("providers.defaultKey") : translate("providers.numberedKey", { n: String(index + 1) });
}

/** Limits that fit both the model and a sensible bill. */
export function limitsFor(model: Pick<CatalogModel, "contextTokens" | "maxOutputTokens">) {
	const maxContextTokens = Math.min(CONTEXT, model.contextTokens ?? CONTEXT);
	const maxOutputTokens = Math.min(OUTPUT, model.maxOutputTokens ?? OUTPUT, Math.floor(maxContextTokens / 4));
	return { maxContextTokens, maxOutputTokens };
}

export function createProviders(commands: typeof Commands) {
	let all = $state.raw<Profile[]>([]);

	async function load() {
		all = await commands.providerListProfilesV1();
	}
	function replace(saved: Profile) {
		all = all.some(p => p.id === saved.id) ? all.map(p => (p.id === saved.id ? saved : p)) : [...all, saved];
		return saved;
	}
	async function save(profile: Profile, patch: Partial<ProfileInput>) {
		const { id, name, providerKind, baseUrl, defaultModel, maxContextTokens, maxOutputTokens, enabled } = profile;
		const saved = await commands.providerUpsertProfileV1({ id, name, providerKind, baseUrl, defaultModel, maxContextTokens, maxOutputTokens, enabled, ...patch });
		return replace(saved);
	}

	return {
		/** Deleted profiles stay behind, switched off, while the budget still refers to them. */
		get list() {
			return all.filter(p => p.enabled);
		},
		get: (id: string | null | undefined) => all.find(p => p.id === id && p.enabled),
		load,
		save,
		/** Adds a profile and tries its key by listing the models. Leaves nothing behind when that fails. */
		async connect(service: Service, name: string, baseUrl: string, secret: string): Promise<Profile> {
			const model = service.model || "model";
			const profile = await commands.providerUpsertProfileV1({ name, providerKind: service.kind, baseUrl, defaultModel: model, ...limitsFor({ contextTokens: null, maxOutputTokens: null }), enabled: true });
			try {
				if (secret.trim()) await commands.providerSetSecretV1(profile.id, secret);
				// Servers people run themselves may have no list, and then the model is typed in.
				const models = await commands.providerModelCatalogV1(profile.id).catch(error => {
					if (service.id === "custom") return [];
					throw error;
				});
				await load();
				const found = models.find(m => m.id === model) ?? (service.id === "custom" ? models[0] : undefined);
				return found ? await this.pick(this.get(profile.id)!, found) : this.get(profile.id)!;
			} catch (error) {
				await commands.providerDeleteProfileV1(profile.id).catch(() => {});
				await load();
				throw error;
			}
		},
		async setSecret(id: string, secret: string) {
			await commands.providerSetSecretV1(id, secret);
			await load();
		},
		async addKey(id: string, label: string, secret: string, activate = true): Promise<Profile> {
			return replace(await commands.providerAddApiKeyV1(id, label, secret, activate));
		},
		async renameKey(id: string, keyId: string, label: string): Promise<Profile> {
			return replace(await commands.providerRenameApiKeyV1(id, keyId, label));
		},
		async deleteKey(id: string, keyId: string): Promise<Profile> {
			return replace(await commands.providerDeleteApiKeyV1(id, keyId));
		},
		async selectKey(id: string, keyId: string): Promise<Profile> {
			return replace(await commands.providerSelectApiKeyV1(id, keyId));
		},
		/** Makes `model` the profile's own, saving the price the provider offers so it can be called. */
		async pick(profile: Profile, model: CatalogModel): Promise<Profile> {
			await this.keepPrice(profile.id, model);
			return save(profile, { defaultModel: model.id, ...limitsFor(model) });
		},
		/** A price only the provider's list tells is saved, so that the budget can count the calls. */
		async keepPrice(id: string, model: CatalogModel) {
			if (model.source === "offered" && model.price) await commands.providerSetModelPriceV1(id, model.id, model.price);
		},
		price: (id: string, model: string) => commands.providerModelPriceV1(id, model),
		setPrice: (id: string, model: string, price: ModelPrice) => commands.providerSetModelPriceV1(id, model, price),
		catalog: (id: string) => commands.providerModelCatalogV1(id),
		async remove(id: string) {
			await commands.providerDeleteProfileV1(id);
			await load();
		},
	};
}
export type Providers = ReturnType<typeof createProviders>;
