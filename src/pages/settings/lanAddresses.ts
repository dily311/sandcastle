/**
 * Saved addresses all stay, first, since one of them may be the one that answers now.
 * Found ones only fill the room left up to `limit`.
 */
export function mergeLanAddresses(saved: readonly string[], found: readonly string[], limit = 16): string[] {
	const seen = new Set<string>();
	const unique = (list: readonly string[]) =>
		list.filter(address => {
			const key = address.toLowerCase();
			if (seen.has(key)) return false;
			seen.add(key);
			return true;
		});
	const kept = unique(saved);
	return [...kept, ...unique(found).slice(0, Math.max(0, limit - kept.length))];
}
