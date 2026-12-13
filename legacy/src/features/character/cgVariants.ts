// 대화 CG 같은 키 묶기 (5-E-25) 및 에셋 버전 폴백:
// - `smile.png`·`smile-1.png`…를 키 `smile` 하나로. 보일 때는 메시지마다 하나를 고른다 (다시 그려도 같은 것)
// - 선택된 에셋 버전(폴더)에 있는 키워드를 우선 사용하고, 선택된 버전에 없는 키워드는 기본(루트 폴더 "") 에셋으로 폴백한다.

/** 끝의 `-숫자`를 뗀 묶음 키 (백엔드 chat_images::base_key와 같은 규칙) */
export function baseKey(key: string): string {
	const m = /^(.+)-(\d+)$/.exec(key);
	return m ? m[1] : key;
}

const normFolder = (folder: string | null | undefined) => (folder ?? "").trim().toLowerCase();
const normKey = (key: string) => key.trim().toLowerCase();

/**
 * 현재 선택된 에셋 버전(`activeVersion`)의 항목을 우선하고,
 * 선택된 버전에 없는 키워드는 기본 폴더(`""`) 항목으로 채워 돌려준다.
 * 다른 미선택 하위 폴더의 항목은 포함하지 않는다.
 */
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
	// 대소문자가 다른 `<cg>Smile</cg>` / `<cg>smile</cg>` 도 찾을 수 있게 소문자 키를 보강한다 (원래 키가 이미 있으면 덮지 않음)
	for (const [k, list] of Object.entries(out)) {
		const lower = k.toLowerCase();
		if (!(lower in out)) out[lower] = list;
	}
	return out;
}

/**
 * 키 → 그림 주소들.
 * - `group`이면 묶음 키로 모으고 원래 키로도 찾을 수 있게 둔다.
 * - `activeVersion`이 주어지면 해당 폴더의 키를 우선 쓰고, 없는 키(개별 키·묶음 키 모두)만 기본 폴더(`""`)에서 가져온다.
 */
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

/** `<cg>키</cg>` 태그 문자열로 이미지 주소를 찾는다 (앞뒤 공백·따옴표·대소문자·확장자 차이 허용) */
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

/** 이 메시지에서 보일 그림: 묶음이면 메시지 id·키로 하나를 고른다 */
export function pickVariants(variants: Record<string, string[]>, seed: string): Record<string, string> {
	return Object.fromEntries(Object.entries(variants).map(([k, list]) => [k, list.length > 1 ? list[hash(`${seed}:${k.toLowerCase()}`) % list.length] : list[0]]));
}
