export function fillNames(text: string, names: { char?: string; user?: string }): string {
	return text.replace(/\{\{\s*(char|user)\s*\}\}/gi, (m, k: string) =>
		(k.toLowerCase() === "char" ? names.char : names.user) || m,
	);
}
