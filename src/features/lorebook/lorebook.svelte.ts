import type {
	WorldInfoBookCount,
	WorldInfoBook_Serialize as Book,
	WorldInfoEntry as Entry,
	WorldInfoEntryInput_Deserialize as EntryInput,
} from "$/ipc/bindings";
import { library } from "$/features/character/library.svelte";
import { moveItem } from "$shared/dnd/sortable.svelte";
import { call, commands } from "$shared/ipc/client";
import { confirmAction } from "$shared/stores/confirm.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import { lorebookText } from "./labels";

export type { Book, Entry, EntryInput };

const src = { source: "lorebook" };
const DRAFT = "draft:";

export const entryTitle = (e: Pick<Entry, "comment" | "keys">) =>
	e.comment.trim() || e.keys.join(", ") || lorebookText.untitledEntry();
export const isDraft = (e: Pick<Entry, "id">) => e.id.startsWith(DRAFT);
export const isValid = (e: Pick<Entry, "keys" | "constant">) => e.constant || e.keys.length > 0;

class Lorebook {
	books = $state<Book[]>([]);
	counts = $state<Record<string, { entries: number; enabled: number }>>({});
	entries = $state<Record<string, Entry[]>>({});
	loaded = $state(false);

	async load() {
		const [books, counts] = await Promise.all([
			call(commands.getAllWorldinfoBooks(), { ...src, silent: true }).catch(() => [] as Book[]),
			call(commands.worldinfoEntryCounts(), { ...src, silent: true }).catch(() => [] as WorldInfoBookCount[]),
		]);
		const bookList = Array.isArray(books) ? books : [];
		const countList = Array.isArray(counts) ? counts : [];
		this.books = [...bookList].sort((a, b) => a.name.localeCompare(b.name, "ko"));
		this.counts = Object.fromEntries(countList.map((c) => [c.bookId, { entries: c.entries, enabled: c.enabled }]));
		this.loaded = true;
	}
	book(id: string | null | undefined) {
		return id ? this.books.find((b) => b.id === id) : undefined;
	}

	async loadEntries(bookId: string, force = false) {
		if (this.entries[bookId] && !force) return this.entries[bookId];
		const list = await call(commands.getWorldinfoEntries(bookId), src);
		this.entries[bookId] = sortEntries(Array.isArray(list) ? list : []);
		return this.entries[bookId];
	}

	async create(name: string, description: string | null = null) {
		const b = await call(commands.createWorldinfoBook({ name, description }), src);
		this.books = [...this.books, b].sort((a, c) => a.name.localeCompare(c.name, "ko"));
		this.entries[b.id] = [];
		this.counts[b.id] = { entries: 0, enabled: 0 };
		return b;
	}
	async update(id: string, patch: { name: string; description: string | null }) {
		await call(commands.updateWorldinfoBook(id, { name: patch.name, description: patch.description }), src);
		const b = this.book(id);
		if (b) Object.assign(b, patch, { updatedAt: Date.now() });
	}
	async remove(b: Book, toast = true) {
		const n = this.counts[b.id]?.entries ?? 0;
		const ok = await confirmAction({
			title: lorebookText.deleteTitle(),
			message: lorebookText.deleteMsg(b.name, n),
			confirmLabel: lorebookText.deleteConfirm(),
			danger: true,
		});
		if (!ok) return false;
		await call(commands.deleteWorldinfoBook(b.id), src);
		if (toast) toasts.success(lorebookText.deletedToast());
		this.books = this.books.filter((x) => x.id !== b.id);
		delete this.entries[b.id];
		await library.load();
		return true;
	}

	addDraft(bookId: string): Entry {
		const e: Entry = {
			id: `${DRAFT}${Date.now().toString(36)}`,
			bookId,
			keys: [],
			secondaryKeys: [],
			content: "",
			enabled: true,
			priority: 100,
			constant: false,
			comment: "",
			category: "",
		};
		this.entries[bookId] = [e, ...(this.entries[bookId] ?? [])];
		return e;
	}
	async saveEntry(e: Entry): Promise<Entry> {
		const input: EntryInput = { ...e, id: isDraft(e) ? null : e.id };
		const saved = await call(commands.upsertWorldinfoEntry(input), { ...src, silent: true });
		const list = this.entries[e.bookId] ?? [];
		const i = list.findIndex((x) => x.id === e.id);
		if (i >= 0) list[i] = saved;
		else list.unshift(saved);
		this.recount(e.bookId);
		return saved;
	}
	async duplicate(e: Entry) {
		if (isDraft(e)) return;
		await this.saveEntry({
			...e,
			id: `${DRAFT}${Date.now().toString(36)}`,
			comment: e.comment ? lorebookText.copySuffix(e.comment) : "",
		});
	}
	async removeEntry(e: Entry) {
		if (!isDraft(e)) await call(commands.deleteWorldinfoEntry(e.id), src);
		this.entries[e.bookId] = (this.entries[e.bookId] ?? []).filter((x) => x.id !== e.id);
		this.recount(e.bookId);
	}
	async reorder(bookId: string, from: number, to: number) {
		const list = this.entries[bookId];
		if (!list) return;
		const next = moveItem(list, from, to);
		const changed = reprioritize(next, to);
		this.entries[bookId] = next;
		for (const e of changed) if (!isDraft(e)) await this.saveEntry(e);
	}

	private recount(bookId: string) {
		const list = (this.entries[bookId] ?? []).filter((e) => !isDraft(e));
		this.counts[bookId] = { entries: list.length, enabled: list.filter((e) => e.enabled).length };
	}

	usage(bookId: string) {
		return {
			characters: library.characters.filter((c) => c.worldInfoIds.includes(bookId)),
			personas: library.personas.filter((p) => p.worldInfoIds.includes(bookId)),
		};
	}

	reset() {
		this.books = [];
		this.counts = {};
		this.entries = {};
		this.loaded = false;
	}
}

export function reprioritize(list: Entry[], to: number): Entry[] {
	const prev = list[to - 1];
	const nextE = list[to + 1];
	const cur = list[to];
	let p: number | null = null;
	if (!prev && nextE) p = (nextE.priority ?? 0) + 10;
	else if (prev && !nextE) p = (prev.priority ?? 0) - 10;
	else if (prev && nextE && (prev.priority ?? 0) - (nextE.priority ?? 0) >= 2) {
		p = Math.floor(((prev.priority ?? 0) + (nextE.priority ?? 0)) / 2);
	}
	if (p !== null || !prev) {
		if (p !== null && cur.priority !== p) {
			cur.priority = p;
			return [cur];
		}
		return [];
	}
	const changed: Entry[] = [];
	list.forEach((e, i) => {
		const want = (list.length - i) * 10;
		if (e.priority !== want) {
			e.priority = want;
			changed.push(e);
		}
	});
	return changed;
}

export function sortEntries(list: Entry[]) {
	return [...list].sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0) || entryTitle(a).localeCompare(entryTitle(b), "ko"));
}

export const lorebook = new Lorebook();

export const DEFAULT_CATEGORIES = ["캐릭터", "장소", "아이템", "이벤트", "세계"]; // i18n-ignore: canonical DB category keys
export const CAST_CATEGORY = DEFAULT_CATEGORIES[0];
export function categoriesOf(entries: { category: string }[]): string[] {
	const extra = [
		...new Set(entries.map((e) => (e.category ?? "").trim()).filter((c) => c && !DEFAULT_CATEGORIES.includes(c))),
	].sort((a, b) => a.localeCompare(b, "ko"));
	return [...DEFAULT_CATEGORIES, ...extra];
}
