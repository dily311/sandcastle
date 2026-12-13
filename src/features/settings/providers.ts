export interface ProviderPreset {
	value: string;
	label: string;
	defaultBaseUrl: string;
	defaultModel: string;
}

export const PROVIDER_PRESETS: readonly ProviderPreset[] = [
	{
		value: "openai",
		label: "OpenAI",
		defaultBaseUrl: "https://api.openai.com/v1",
		defaultModel: "gpt-4.1",
	},
	{
		value: "anthropic",
		label: "Anthropic (Claude)",
		defaultBaseUrl: "https://api.anthropic.com",
		defaultModel: "claude-sonnet-4-6",
	},
	{
		value: "gemini",
		label: "Google (Gemini)",
		defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta",
		defaultModel: "gemini-2.5-pro",
	},
	{
		value: "vertexai",
		label: "Google Vertex AI",
		defaultBaseUrl: "",
		defaultModel: "gemini-2.5-pro",
	},
];

export function findProviderPreset(provider: string): ProviderPreset | undefined {
	const key = provider.trim().toLowerCase();
	return PROVIDER_PRESETS.find((p) => p.value === key);
}

export function providerLabel(provider: string): string {
	return findProviderPreset(provider)?.label ?? provider;
}

export function isKeylessLocalProfile(provider: string, baseUrl: string | null | undefined): boolean {
	if (provider.trim().toLowerCase() !== "openai") return false;
	const trimmed = (baseUrl ?? "").trim();
	if (!trimmed) return false;
	const withoutScheme = trimmed.replace(/^https?:\/\//i, "");
	const authority = withoutScheme.split("/")[0] ?? "";
	const host = (authority.startsWith("[") ? authority.slice(1).split("]")[0] : authority.split(":")[0]).toLowerCase();
	if (["localhost", "127.0.0.1", "::1", "0.0.0.0", "host.docker.internal"].includes(host) || host.endsWith(".local")) {
		return true;
	}
	return (
		/^10\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host) ||
		/^192\.168\.\d{1,3}\.\d{1,3}$/.test(host) ||
		/^172\.(1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}$/.test(host)
	);
}
