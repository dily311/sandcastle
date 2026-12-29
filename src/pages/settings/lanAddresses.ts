/**
 * Saved addresses stay first, since one of them may be the one that answers now.
 * Found ones are added after them; when there is no room, the last saved ones give way.
 */
export function mergeAddresses(saved: readonly string[], found: readonly string[], max: number): string[] {
	const seen = new Set<string>();
	const unique = (list: readonly string[]) => list.filter(address => {
		const key = address.toLowerCase();
		if (seen.has(key)) return false;
		seen.add(key);
		return true;
	});
	const kept = unique(saved);
	const fresh = unique(found).slice(0, max);
	return [...kept.slice(0, Math.max(0, max - fresh.length)), ...fresh];
}
