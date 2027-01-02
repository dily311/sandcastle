/** Restricted theme CSS: declarations only, no selectors or resource values from input. */
export const snippetRegions = ["message-name", "message-text"] as const;
export type SnippetRegion = typeof snippetRegions[number];
export interface ThemeSnippet { id: string; name: string; region: SnippetRegion; enabled: boolean; source: string }
const rules: Record<string, RegExp> = {
	color: /^#[0-9a-f]{6}$/i,
	"background-color": /^#[0-9a-f]{6}$/i,
	"border-radius": /^(?:[0-9]|1[0-6])px$/,
	"font-weight": /^(?:normal|bold)$/,
	"font-style": /^(?:normal|italic)$/,
	"letter-spacing": /^(?:0|1|2)px$/,
};
/** Reject the entire input if even one declaration is outside the restricted grammar. */
export function compileDeclarations(source: string): string | null {
	if (source.length > 1200) return null;
	const declarations: string[] = [];
	for (const raw of source.split(";")) {
		const line = raw.trim();
		if (!line) continue;
		const match = /^([a-z-]+)\s*:\s*([^:]+)$/.exec(line);
		if (!match || !Object.hasOwn(rules, match[1]) || !rules[match[1]].test(match[2])) return null;
		declarations.push(match[1] + ":" + match[2].toLowerCase());
	}
	return declarations.join(";");
}
export function readSnippets(raw: unknown): ThemeSnippet[] {
	if (!Array.isArray(raw)) return [];
	const out: ThemeSnippet[] = [];
	for (const item of raw.slice(0, 20)) {
		if (!item || typeof item.id !== "string" || !/^[\w-]{1,80}$/.test(item.id) || out.some(x => x.id === item.id) ||
			typeof item.name !== "string" || !item.name.trim() || typeof item.source !== "string" || compileDeclarations(item.source) === null ||
			!snippetRegions.includes(item.region)) continue;
		out.push({ id: item.id, name: item.name.trim().slice(0, 80), region: item.region, enabled: item.enabled === true, source: item.source });
	}
	return out;
}
export function snippetStyle(items: ThemeSnippet[], region: SnippetRegion, enabled: boolean): string {
	return enabled ? readSnippets(items).filter(item => item.enabled && item.region === region).map(item => compileDeclarations(item.source)).filter(Boolean).join(";") : "";
}

export function snippetCss(items: ThemeSnippet[], scope = ""): string[] {
	return snippetRegions.flatMap(region => {
		const declarations = snippetStyle(items, region, true);
		const part = region === "message-name" ? '[data-part="message-name"]' : '[data-part="prose"] > [data-part="theme-prose"]';
		return declarations ? [`:root${scope}[data-custom-snippets] [data-part="messages"] ${part}{${declarations}}`] : [];
	});
}
