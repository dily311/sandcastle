import type {
	CatalogModelV1_Serialize as CatalogModel,
	ModelPriceV1_Deserialize as ModelPrice,
	ProviderProfileV1 as Profile,
	UpsertProviderProfileInputV1_Deserialize as ProfileInput,
	commands as Commands,
} from "$/lib/bindings";
import { CONTEXT, OUTPUT, type Service } from "./services";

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
	async function save(profile: Profile, patch: Partial<ProfileInput>) {
		const { id, name, providerKind, baseUrl, defaultModel, maxContextTokens, maxOutputTokens, enabled } = profile;
		const saved = await commands.providerUpsertProfileV1({ id, name, providerKind, baseUrl, defaultModel, maxContextTokens, maxOutputTokens, enabled, ...patch });
		all = all.map(p => (p.id === saved.id ? saved : p));
		return saved;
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
