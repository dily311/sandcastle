import type { LibraryItemV1_Serialize as Item } from "$/lib/bindings";

/** One entry of a lorebook. Files call its parts by different names, and the names a file uses are kept. */
export interface Lore {
	name: string;
	keys: string[];
	content: string;
	/** Told every time, whether a keyword came up or not. */
	constant: boolean;
	enabled: boolean;
}
type Raw = Record<string, unknown>;
const isRaw = (value: unknown): value is Raw => typeof value === "object" && value !== null && !Array.isArray(value);
const words = (value: unknown) => (Array.isArray(value) ? value.filter(w => typeof w === "string") : []);

function read(item: Item): { book: Raw; ids: string[]; list: Raw[] } {
	let book: unknown;
	try {
		book = JSON.parse(item.dataJson);
	} catch {
		book = {};
	}
	const raw = isRaw(book) ? book : {};
	const entries = Object.entries(isRaw(raw.entries) || Array.isArray(raw.entries) ? raw.entries : {}).filter((e): e is [string, Raw] => isRaw(e[1]));
	return { book: raw, ids: entries.map(e => e[0]), list: entries.map(e => e[1]) };
}
const text = (value: unknown) => (typeof value === "string" ? value : "");

export const loreOf = (item: Item): Lore[] =>
	read(item).list.map(e => ({
		name: text(e.comment) || text(e.name),
		keys: words(e.keys ?? e.key),
		content: text(e.content),
		constant: e.constant === true,
		enabled: typeof e.disable === "boolean" ? !e.disable : e.enabled !== false,
	}));

/** The ids the engine knows the entries by. */
export const entryIdsOf = (item: Item): string[] => {
	const { ids, list } = read(item);
	return list.map((e, i) => (typeof e.uid === "string" || typeof e.uid === "number" ? String(e.uid) : ids[i]));
};
const written = (raw: Raw, lore: Lore): Raw => {
	const { disable: _, ...rest } = raw;
	return { ...rest, comment: lore.name, ["key" in raw && !("keys" in raw) ? "key" : "keys"]: lore.keys, content: lore.content, constant: lore.constant, enabled: lore.enabled };
};
/** The book with the entry at `index` changed, taken out (null), or added at the end. */
export function withLore(item: Item, index: number, lore: Lore | null): string {
	const { book, ids, list } = read(item);
	const next = ids.map((id, i) => [id, i === index && lore ? written(list[i], lore) : list[i]] as const).filter((_, i) => lore || i !== index);
	if (lore && index >= list.length) next.push([crypto.randomUUID(), written({ uid: crypto.randomUUID(), order: 100 }, lore)]);
	return JSON.stringify({ ...book, entries: Array.isArray(book.entries) || !isRaw(book.entries) ? next.map(e => e[1]) : Object.fromEntries(next) });
}

/** The book with its entries placed in `indices` order, updating descending prompt order to match. */
export function reorderLore(item: Item, indices: readonly number[]): string {
	const { book, ids, list } = read(item);
	if (indices.length !== list.length) return item.dataJson;
	const seen = new Set(indices);
	if (seen.size !== list.length || indices.some(i => i < 0 || i >= list.length)) return item.dataJson;
	const total = indices.length;
	const reordered = indices.map((orig, pos) => {
		const raw = list[orig];
		const id = ids[orig];
		const order = total - pos;
		const updated: Raw = { ...raw, order };
		if ("insertion_order" in raw) updated.insertion_order = order;
		return [id, updated] as const;
	});
	if (Array.isArray(book.entries) || !isRaw(book.entries)) {
		return JSON.stringify({ ...book, entries: reordered.map(e => e[1]) });
	}
	const hasIntegerKeys = reordered.some(([id]) => /^(0|[1-9]\d*)$/.test(id));
	const entries = hasIntegerKeys
		? Object.fromEntries(reordered.map(([id, raw], pos) => [String(pos), raw.uid === undefined ? { ...raw, uid: id } : raw]))
		: Object.fromEntries(reordered);
	return JSON.stringify({ ...book, entries });
}
