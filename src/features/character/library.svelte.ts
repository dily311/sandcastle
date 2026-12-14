import {
	events,
	type AssetZipProgress,
	type CharacterImage_Serialize as CharacterImage,
	type Character_Serialize as Character,
	type LibraryItem,
	type Persona_Serialize as Persona,
	type ProviderProfile_Serialize as ApiProfile,
	type StoryInfo_Serialize as StoryInfo,
} from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { onStoriesChange } from "$/features/scene/storyEvents";

export type { AssetZipProgress, Character, CharacterImage, Persona, ApiProfile, StoryInfo };

export interface ZipImportResult {
	added: number;
	total: number;
	failed: number;
	cancelled: boolean;
}

export interface PresetOption {
	id: string;
	name: string;
}

const src = { source: "character" };

function isArray<T>(v: unknown): v is T[] {
	return Array.isArray(v);
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
	return typeof v === "object" && v !== null && !Array.isArray(v);
}

class Library {
	characters = $state<Character[]>([]);
	personas = $state<Persona[]>([]);
	presets = $state<PresetOption[]>([]);
	apis = $state<ApiProfile[]>([]);
	stories = $state<StoryInfo[]>([]);
	images = $state<Record<string, CharacterImage[]>>({});
	assetVersion = $state<Record<string, string | null>>({});
	zipProgress = $state<Record<string, AssetZipProgress>>({});
	defaultPersonaId = $state<string | null>(null);
	loaded = $state(false);

	async load() {
		const [characters, personas, presetsRaw, apis, stories, conv] = await Promise.all([
			call(commands.getAllCharacters(), { ...src, silent: true }).catch(() => []),
			call(commands.getAllPersonas(), { ...src, silent: true }).catch(() => []),
			call(commands.listLibrary("preset"), { ...src, silent: true }).catch(() => []),
			call(commands.listProfiles(), { ...src, silent: true }).catch(() => []),
			call(commands.listStories(), { ...src, silent: true }).catch(() => []),
			call(commands.getConvSettings(), { ...src, silent: true }).catch(() => null),
		]);
		this.characters = isArray<Character>(characters) ? characters : [];
		this.personas = isArray<Persona>(personas) ? personas : [];
		this.presets = isArray<LibraryItem>(presetsRaw)
			? presetsRaw.filter((x) => x.kind === "preset").map((x) => ({ id: x.id, name: x.name }))
			: [];
		this.apis = isArray<ApiProfile>(apis) ? apis : [];
		this.stories = isArray<StoryInfo>(stories) ? stories : [];
		this.defaultPersonaId = isPlainObject(conv) && typeof conv.defaultPersonaId === "string" ? conv.defaultPersonaId : null;
		this.loaded = true;
	}

	async reloadStories() {
		const stories = await call(commands.listStories(), { ...src, silent: true }).catch(() => null);
		if (isArray<StoryInfo>(stories)) this.stories = stories;
	}

	async refreshApis() {
		const apis = await call(commands.listProfiles(), { ...src, silent: true }).catch(() => null);
		if (isArray<ApiProfile>(apis)) this.apis = apis;
	}

	private charById = $derived(new Map(this.characters.map((c) => [c.id, c])));
	private personaById = $derived(new Map(this.personas.map((p) => [p.id, p])));

	character(id: string | null | undefined) {
		return id ? this.charById.get(id) : undefined;
	}
	characterByName(name: string) {
		const q = name.trim().toLowerCase();
		return q ? this.characters.find((c) => c.name.trim().toLowerCase() === q) : undefined;
	}
	persona(id: string | null | undefined) {
		return id ? this.personaById.get(id) : undefined;
	}
	story(id: string | null | undefined) {
		return id ? this.stories.find((s) => s.id === id) : undefined;
	}

	storiesOfCharacter(charId: string): StoryInfo[] {
		return this.stories.filter((s) => s.people.includes(charId));
	}
	storiesOfPersona(personaId: string): StoryInfo[] {
		return this.stories.filter((s) => s.persona === personaId);
	}

	async setDefaultPersona(id: string) {
		await call(commands.setSystemDefaultPersona(id), src);
		this.defaultPersonaId = id;
	}

	async setCharacterWorldInfo(charId: string, worldInfoIds: string[]) {
		const ch = this.character(charId);
		if (!ch) return;
		const saved = await call(
			commands.updateCharacter(charId, {
				name: ch.name,
				avatar: ch.avatar ?? null,
				description: ch.description,
				alternateDescriptions: ch.alternateDescriptions,
				firstMessage: ch.firstMessage ?? null,
				alternateFirstMessage: ch.alternateFirstMessage,
				exampleDialogue: ch.exampleDialogue ?? null,
				systemPromptOverride: ch.systemPromptOverride ?? null,
				creatorNotes: ch.creatorNotes ?? null,
				worldInfoIds,
				tags: ch.tags,
				color: ch.color ?? null,
				category: ch.category ?? null,
				defaultPersonaId: ch.defaultPersonaId ?? null,
				defaultPromptPresetId: ch.defaultPromptPresetId ?? null,
				favorite: ch.favorite,
			}),
			src,
		);
		this.characters = this.characters.map((c) => (c.id === charId ? saved : c));
	}

	async loadImages(charId: string) {
		const [imgs, version] = await Promise.all([
			call(commands.listCharacterImages(charId), { ...src, silent: true }).catch(() => []),
			call(commands.getCharacterAssetVersion(charId), { ...src, silent: true }).catch(() => null),
		]);
		this.images[charId] = isArray<CharacterImage>(imgs) ? imgs : [];
		this.assetVersion[charId] = typeof version === "string" ? version : null;
	}

	async setAssetVersion(charId: string, version: string | null) {
		await call(commands.setCharacterAssetVersion(charId, version), src);
		this.assetVersion[charId] = version;
	}

	async addImages(charId: string, paths: string[]) {
		if (!paths.length) return;
		await call(commands.addCharacterImages(charId, paths), src);
		await this.loadImages(charId);
	}

	async addImagesZip(charId: string, zipPath: string): Promise<ZipImportResult> {
		let jobId: string | null = null;
		let lastRefreshedDone = 0;
		const buffered: AssetZipProgress[] = [];
		let unlisten: (() => void) | null = null;

		const cleanup = () => {
			if (unlisten) {
				unlisten();
				unlisten = null;
			}
			const next = { ...this.zipProgress };
			delete next[charId];
			this.zipProgress = next;
		};

		let resolveDone!: (res: ZipImportResult) => void;
		const donePromise = new Promise<ZipImportResult>((resolve) => {
			resolveDone = resolve;
		});

		const handleProgress = (p: AssetZipProgress) => {
			if (jobId === null) {
				buffered.push(p);
				return;
			}
			if (p.jobId !== jobId) return;
			this.zipProgress = { ...this.zipProgress, [charId]: p };
			if (!p.finished && p.done > lastRefreshedDone) {
				lastRefreshedDone = p.done;
				void this.loadImages(charId);
			}
			if (p.finished) {
				cleanup();
				void this.loadImages(charId).finally(() => {
					resolveDone({
						added: Math.max(0, p.done - p.failed),
						total: p.total,
						failed: p.failed,
						cancelled: p.cancelled,
					});
				});
			}
		};

		unlisten = await events.assetZipProgress.listen((ev) => {
			handleProgress(ev.payload);
		});

		try {
			const startedId = await call(commands.startAssetZip(charId, zipPath), src);
			jobId = startedId;
			this.zipProgress = {
				...this.zipProgress,
				[charId]: { jobId: startedId, done: 0, total: 0, failed: 0, finished: false, cancelled: false },
			};
			for (const p of buffered.splice(0)) {
				handleProgress(p);
			}
		} catch (e) {
			cleanup();
			throw e;
		}

		return await donePromise;
	}

	async cancelImagesZip(charId: string) {
		const job = this.zipProgress[charId];
		if (!job) return;
		await call(commands.cancelAssetZip(job.jobId), { ...src, silent: true }).catch(() => {});
	}

	async updateImage(
		img: CharacterImage,
		p: Partial<Pick<CharacterImage, "key" | "enabled" | "sortOrder" | "folder">>,
	) {
		const next = {
			key: img.key,
			enabled: img.enabled,
			sortOrder: img.sortOrder,
			folder: img.folder,
			...p,
		};
		const saved = await call(commands.updateCharacterImage(img.id, next), src);
		const list = this.images[img.characterId] ?? [];
		const i = list.findIndex((x) => x.id === img.id);
		if (i >= 0) list[i] = saved;
	}

	async removeImage(img: CharacterImage) {
		await call(commands.deleteCharacterImage(img.id), src);
		this.images[img.characterId] = (this.images[img.characterId] ?? []).filter((x) => x.id !== img.id);
	}

	dropImagePaths(paths: string[]) {
		if (!paths.length) return;
		const norm = (p: string) => p.replace(/\\/g, "/").toLowerCase();
		const gone = new Set(paths.map(norm));
		const next: Record<string, CharacterImage[]> = {};
		let changed = false;
		for (const [cid, list] of Object.entries(this.images)) {
			const filtered = list.filter((img) => !gone.has(norm(img.path)));
			if (filtered.length !== list.length) changed = true;
			next[cid] = filtered;
		}
		if (changed) this.images = next;
	}

	reset() {
		this.characters = [];
		this.personas = [];
		this.presets = [];
		this.apis = [];
		this.stories = [];
		this.images = {};
		this.assetVersion = {};
		this.zipProgress = {};
		this.defaultPersonaId = null;
		this.loaded = false;
	}
}

export const library = new Library();

onStoriesChange(() => {
	if (library.loaded) void library.reloadStories();
});
