import type { ProviderKindV1 as Kind } from "$/lib/bindings";

export interface Service {
	id: string;
	name: string;
	kind: Kind;
	baseUrl: string;
	/** Used until the person picks one from the list. */
	model: string;
	/** Where a key comes from. */
	keys: string;
}

/** Shortcuts for the services people use. Anything else goes through "custom". */
export const services: Service[] = [
	{ id: "openrouter", name: "OpenRouter", kind: "openai", baseUrl: "https://openrouter.ai/api/v1", model: "anthropic/claude-haiku-5.5", keys: "openrouter.ai/keys" },
	{ id: "gemini", name: "Google AI Studio", kind: "gemini", baseUrl: "", model: "gemini-3-flash-preview", keys: "aistudio.google.com/apikey" },
	{ id: "claude", name: "Claude", kind: "claude", baseUrl: "", model: "claude-sonnet-5-6", keys: "platform.claude.com" },
	{ id: "openai", name: "OpenAI", kind: "openai", baseUrl: "https://api.openai.com/v1", model: "gpt-5-mini", keys: "platform.openai.com/api-keys" },
	{ id: "vertex", name: "Vertex AI", kind: "vertex", baseUrl: "global", model: "gemini-3.8-flash", keys: "console.cloud.google.com" },
	{ id: "novelai", name: "NovelAI", kind: "novelai", baseUrl: "", model: "glm-4-6", keys: "novelai.net" },
	{ id: "nvidia", name: "NVIDIA", kind: "openai", baseUrl: "https://integrate.api.nvidia.com/v1", model: "qwen/qwen4-35b-a3b", keys: "build.nvidia.com" },
];
export const custom: Service = { id: "custom", name: "", kind: "openai", baseUrl: "", model: "", keys: "" };

export function serviceName(profile: { providerKind: Kind; baseUrl: string }): string {
	const found = services.find(s => s.kind === profile.providerKind && (s.kind !== "openai" || s.baseUrl === profile.baseUrl));
	return found?.name ?? (profile.baseUrl || profile.providerKind);
}
/** Prompts longer than this cost more than a story needs, so larger models start here. */
export const CONTEXT = 64_000;
/** Room for models that think before they answer. */
export const OUTPUT = 8_192;
