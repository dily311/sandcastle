// 대화 CG 같은 키 묶기 (5-E-25) 및 에셋 버전 폴백

export function baseKey(key: string): string {
	const m = /^(.+)-(\d+)$/.exec(key);
	return m ? m[1] : key;
}

const normFolder = (folder: string | null | undefined) => (folder ?? "").trim().toLowerCase();
const normKey = (key: string) => key.trim().toLowerCase();

export function resolveVersionItems<T extends { key: string; folder?: string | null }>(
	items: T[],
	activeVersion?: string | null,
	group = false,
): T[] {
	const v = normFolder(activeVersion);
	const primary = items.filter((i) => normFolder(i.folder) === v);
	if (!v) return primary;

	const seenKeys = new Set(primary.map((i) => normKey(i.key)));
	const seenBases = group ? new Set(primary.map((i) => normKey(baseKey(i.key.trim())))) : null;
	const fallback = items.filter((i) => {
		if (normFolder(i.folder) !== "") return false;
		const k = normKey(i.key);
		if (seenKeys.has(k)) return false;
		if (seenBases && seenBases.has(normKey(baseKey(i.key.trim())))) return false;
		return true;
	});
	return [...primary, ...fallback];
}

function buildVariantMap(items: { key: string; src: string | null }[], group: boolean): Record<string, string[]> {
	const out: Record<string, string[]> = {};
	const add = (k: string, src: string) => {
		const list = (out[k] ??= []);
		if (!list.includes(src)) list.push(src);
	};
	for (const { key, src } of items) {
		if (!src) continue;
		const trimmed = key.trim();
		if (!trimmed) continue;
		add(trimmed, src);
		const b = baseKey(trimmed);
		if (group && b !== trimmed) add(b, src);
	}
	for (const [k, list] of Object.entries(out)) {
		const lower = k.toLowerCase();
		if (!(lower in out)) out[lower] = list;
	}
	return out;
}

export function cgVariants(
	items: { key: string; src: string | null; folder?: string | null }[],
	group: boolean,
	activeVersion?: string | null,
): Record<string, string[]> {
	if (activeVersion === undefined) return buildVariantMap(items, group);

	const v = normFolder(activeVersion);
	const primary = buildVariantMap(
		items.filter((i) => normFolder(i.folder) === v),
		group,
	);
	if (!v) return primary;

	const fallback = buildVariantMap(
		items.filter((i) => normFolder(i.folder) === ""),
		group,
	);
	const merged: Record<string, string[]> = { ...primary };
	const primaryLower = new Set(Object.keys(primary).map((k) => k.toLowerCase()));
	for (const [k, list] of Object.entries(fallback)) {
		if (!primaryLower.has(k.toLowerCase())) {
			merged[k] = list;
		}
	}
	return merged;
}

export function lookupCg(images: Record<string, string>, rawKey: string): string | undefined {
	const cleaned = rawKey.trim().replace(/^["'`]+|["'`]+$/g, "").trim();
	if (!cleaned) return undefined;
	const direct = images[cleaned] ?? images[cleaned.toLowerCase()];
	if (direct) return direct;
	const stripped = cleaned.replace(/\.(png|jpe?g|webp|gif|avif)$/i, "");
	if (stripped !== cleaned) {
		return images[stripped] ?? images[stripped.toLowerCase()];
	}
	return undefined;
}

function hash(s: string): number {
	let h = 2166136261;
	for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
	return h >>> 0;
}

export function pickVariants(variants: Record<string, string[]>, seed: string): Record<string, string> {
	return Object.fromEntries(
		Object.entries(variants).map(([k, list]) => [
			k,
			list.length > 1 ? list[hash(`${seed}:${k.toLowerCase()}`) % list.length] : list[0],
		]),
	);
}
