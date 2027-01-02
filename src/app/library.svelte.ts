import type {
	LibraryItemV1_Serialize as Item,
	LibraryKindV1 as Kind,
	LibraryScopeV1 as Scope,
	StoryLibraryBindingV1_Serialize as Binding,
	commands as Commands,
} from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { base64, pick } from "./files";
import type { createImports } from "./imports.svelte";
import { createWrites } from "./writes";
import { isStyle } from "./imageStyles";
import { byName } from "./listing.svelte";

/** Presets, lorebooks, and regexes, and which of them each story uses. */
export function createLibrary(commands: typeof Commands, sealed: () => { expectedVisibilityEpoch: string; expectedRestoreGeneration: string }, importOne: ReturnType<typeof createImports>["single"]) {
	let items = $state.raw<Item[]>([]);
	let bindings = $state.raw(new Map<string, Binding>());

	const keep = (saved: Item) => (items = items.some(i => i.id === saved.id) ? items.map(i => (i.id === saved.id ? saved : i)) : [...items, saved]);
	const keepBinding = (saved: Binding) => (bindings = new Map(bindings).set(saved.storyId, saved));
	async function attempt<T>(work: () => Promise<T>): Promise<T | null> {
		try {
			return await work();
		} catch (error) {
			showError(t("error.save"), error);
			return null;
		}
	}
	const writes = createWrites();
	const load = async () => void (items = await commands.libraryListV1(null, false));

	return {
		load,
		get: (id: string | null | undefined) => items.find(i => i.id === id),
		all: (kind: Kind) => items.filter(i => i.kind === kind && !isStyle(i)),
		styles: () => items.filter(isStyle).toSorted((a, b) => byName(a.name, b.name)),
		/** One kind in the order it applies, or by name where there is no order. */
		of: (kind: Kind, scope: Scope, scopeId: string | null = null) =>
			items.filter(i => i.kind === kind && i.scope === scope && i.scopeId === scopeId).toSorted((a, b) => a.sortOrder - b.sortOrder || byName(a.name, b.name)),
		binding: (story: string) => bindings.get(story),
		async open(story: string) {
			try {
				const [, binding] = await Promise.all([load(), commands.storyGetLibraryBindingV1(story)]);
				keepBinding(binding);
			} catch (error) {
				showError(t("error.load"), error);
			}
		},
		async bind(story: string, change: { presetId?: string | null; lorebookIds?: string[] }) {
			const now = bindings.get(story);
			if (now) await attempt(async () => keepBinding(await commands.storyBindLibraryV1({ storyId: story, presetId: now.presetId, lorebookIds: now.lorebookIds, ...change })));
		},
		/** Saves new contents. What the original file held besides is kept. */
		save: (item: Item, change: Partial<Pick<Item, "name" | "enabled" | "sortOrder" | "dataJson">>) =>
			attempt(async () => {
				const before = items.find(i => i.id === item.id) ?? item;
				const next = { ...before, ...change };
				keep(next);
				const { id, kind, name, scope, scopeId, enabled, sortOrder, dataJson } = next;
				try {
					const saved = await writes.run(id, () => commands.libraryUpsertV1({ id, kind, name, scope, scopeId, enabled, sortOrder, dataJson, rawJson: null }));
					if (writes.idle(id)) keep(saved);
					return saved;
				} catch (error) {
					if (writes.idle(id)) keep(before);
					throw error;
				}
			}),
		add: (kind: Kind, name: string, data: unknown, scope: Scope = "global", scopeId: string | null = null) =>
			attempt(async () => {
				const sortOrder = Math.max(-1, ...items.filter(i => i.kind === kind && i.scope === scope).map(i => i.sortOrder)) + 1;
				const saved = await commands.libraryUpsertV1({ kind, name, scope, scopeId, enabled: true, sortOrder, dataJson: JSON.stringify(data) });
				keep(saved);
				return saved;
			}),
		remove: (id: string) =>
			attempt(async () => {
				const seen = sealed();
				await commands.libraryDeleteV1([id], seen.expectedVisibilityEpoch, seen.expectedRestoreGeneration);
				items = items.filter(i => i.id !== id);
			}),
		/** Asks for a file. Returns what it held of `kind`. */
		async importFile(kind: Kind, scope: Scope = "global", scopeId: string | null = null, given?: File[]): Promise<Item[]> {
			const [file] = given ?? (await pick(".json", false));
			if (!file) return [];
			try {
				const result = await importOne({ fileName: file.name, payloadBase64: await base64(file), scope, scopeId });
				if (!result) return [];
				const { createdItems } = result;
				await load();
				return createdItems.filter(i => i.kind === kind);
			} catch (error) {
				showError(t("error.import", { file: file.name }), error);
				return [];
			}
		},
	};
}
export type Library = ReturnType<typeof createLibrary>;
