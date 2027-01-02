/** Commas separate keywords, except inside /patterns/ (including {1,3} and [,/]). */
export function splitLoreKeys(input: string): string[] {
	const keys: string[] = [];
	let start = 0;
	while (start < input.length) {
		if (input[start] === "," || /\s/.test(input[start])) {
			start++;
			continue;
		}
		let end = start;
		if (input[start] === "/") {
			let inClass = false;
			for (let i = start + 1; i < input.length; i++) {
				const ch = input[i];
				if (ch === "\\") i++;
				else if (ch === "[" && !inClass) {
					inClass = true;
					// A leading ] is literal, also after the negation marker.
					if (input[i + 1] === "^") i++;
					if (input[i + 1] === "]") i++;
				} else if (ch === "]") inClass = false;
				else if (ch === "/" && !inClass) {
					if (/^[a-z]*\s*(?:,|$)/i.test(input.slice(i + 1))) end = i + 1;
					break;
				}
			}
		}
		const comma = input.indexOf(",", end);
		keys.push(input.slice(start, comma < 0 ? input.length : comma).trim());
		if (comma < 0) break;
		start = comma + 1;
	}
	return keys;
}

/** Browser syntax hint and mock preview. Rust performs the actual prompt match.
 * undefined is a plain keyword, null is a malformed pattern. */
export function lorePattern(key: string): RegExp | null | undefined {
	const last = key.lastIndexOf("/");
	if (!key.startsWith("/") || last < 1) return undefined;
	const flags = key.slice(last + 1);
	if (last === 1 || !/^[gimsu]*$/.test(flags) || new Set(flags).size !== flags.length || new TextEncoder().encode(key).length > 2048) return null;
	try {
		// A keyword is a yes/no test. Don't carry lastIndex across messages.
		return new RegExp(key.slice(1, last), flags.replace("g", ""));
	} catch {
		return null;
	}
}
