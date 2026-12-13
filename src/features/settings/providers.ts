import textCatalog from "../../../src-tauri/resources/info/default_text_models.json";

export interface ModelOption {
	label: string;
	modelId: string;
}
export interface ModelGroup {
	label: string;
	model: ModelOption[];
}
export interface Provider {
	label: string;
	provider: string;
	formatType: string;
	baseUrl: string;
	modelList: ModelGroup[];
	keyOptional?: boolean;
}

interface CatalogProvider {
	label: string;
	provider: string;
	modelList: { label: string; model: { label: string; modelId: string; metadata?: TextModelMeta }[] }[];
}

function groupsOf(catalog: { data: CatalogProvider[] }, provider: string): ModelGroup[] {
	const p = catalog.data.find((x) => x.provider.toLowerCase() === provider.toLowerCase());
	return (p?.modelList ?? []).map((g) => ({
		label: g.label,
		model: g.model.map((m) => ({ label: m.label, modelId: m.modelId })),
	}));
}

export function isChatProfile(profile: { formatType: string }): boolean {
	return profile.formatType !== "elevenlabs" && profile.formatType !== "novelai";
}

export const apiLists: Provider[] = [
	{ label: "OpenAI", provider: "OpenAI", formatType: "openai", baseUrl: "https://api.openai.com/v1", modelList: groupsOf(textCatalog, "openai") },
	{ label: "Claude Model", provider: "Anthropic", formatType: "anthropic", baseUrl: "https://api.anthropic.com", modelList: groupsOf(textCatalog, "anthropic") },
	{ label: "Google Model", provider: "google", formatType: "gemini", baseUrl: "https://generativelanguage.googleapis.com/v1beta", modelList: groupsOf(textCatalog, "google") },
	{ label: "Google VertexAI", provider: "VertexAI", formatType: "vertexai", baseUrl: "", modelList: groupsOf(textCatalog, "vertexai") },
	{ label: "OpenRouter", provider: "openrouter", formatType: "openai", baseUrl: "https://openrouter.ai/api/v1", modelList: [] },
	{ label: "DeepSeek", provider: "deepseek", formatType: "openai", baseUrl: "https://api.deepseek.com/", modelList: groupsOf(textCatalog, "deepseek") },
	{ label: "Ollama (Local)", provider: "ollama", formatType: "openai", baseUrl: "http://localhost:11434/v1", modelList: [], keyOptional: true },
	{ label: "LM Studio (Local)", provider: "lmstudio", formatType: "openai", baseUrl: "http://localhost:1234/v1", modelList: [], keyOptional: true },
	{ label: "Local OpenAI-Compatible", provider: "local", formatType: "openai", baseUrl: "http://localhost:8080/v1", modelList: [], keyOptional: true },
];

export interface TextModelMeta {
	contextWindow?: number;
	maxOutputTokens?: number;
	inputModalities?: string[];
	features?: string[];
	reasoning?: { param?: string; levels: string[]; default?: string };
	pricing?: { input: number; output: number; long?: { above: number; input: number; output: number } };
}

const metaById = new Map<string, TextModelMeta>();
for (const p of (textCatalog as { data: CatalogProvider[] }).data) {
	for (const g of p.modelList) {
		for (const m of g.model) {
			if (m.metadata && !metaById.has(m.modelId.toLowerCase())) {
				metaById.set(m.modelId.toLowerCase(), m.metadata as TextModelMeta);
			}
		}
	}
}

export const modelMeta = (modelId: string | null | undefined): TextModelMeta | undefined =>
	modelId ? metaById.get(modelId.trim().toLowerCase()) : undefined;

export const reasoningOf = (modelId: string | null | undefined) => {
	const r = modelMeta(modelId)?.reasoning;
	return r?.levels?.length ? r : undefined;
};

export function findProvider(provider: string | null | undefined): Provider | undefined {
	if (!provider) return undefined;
	const exact = apiLists.find((p) => p.provider === provider);
	if (exact) return exact;
	const lower = provider.trim().toLowerCase();
	return apiLists.find((p) => p.provider.toLowerCase() === lower || p.formatType.toLowerCase() === lower);
}

export function formatTypeOf(provider: string | null | undefined): string {
	return findProvider(provider)?.formatType ?? "openai";
}

export const modelIdsOf = (p: Provider | undefined): string[] =>
	p?.modelList.flatMap((g) => g.model.map((m) => m.modelId)) ?? [];

export function modelLabel(p: Provider | undefined, id: string): string {
	for (const g of p?.modelList ?? []) for (const m of g.model) if (m.modelId === id) return m.label;
	return id;
}

export function isKeylessLocalProfile(
	provider: string | null | undefined,
	formatType: string | null | undefined,
	baseUrl: string | null | undefined,
): boolean {
	if (formatType !== "openai") return false;
	const p = (provider ?? "").trim().toLowerCase();
	if (["ollama", "lmstudio", "lm-studio", "local", "llama.cpp", "vllm"].includes(p)) return true;
	const trimmed = (baseUrl ?? "").trim();
	if (!trimmed) return false;
	const withoutScheme = trimmed.replace(/^https?:\/\//i, "");
	const authority = withoutScheme.split("/")[0] ?? "";
	const host = (authority.startsWith("[") ? authority.slice(1).split("]")[0] : authority.split(":")[0]).toLowerCase();
	if (["localhost", "127.0.0.1", "::1", "0.0.0.0", "host.docker.internal"].includes(host) || host.endsWith(".local")) {
		return true;
	}
	if (
		/^10\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host) ||
		/^192\.168\.\d{1,3}\.\d{1,3}$/.test(host) ||
		/^172\.(1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}$/.test(host)
	) {
		return true;
	}
	return false;
}

export const firstModel = (p: Provider | undefined): string => p?.modelList[0]?.model[0]?.modelId ?? "";
