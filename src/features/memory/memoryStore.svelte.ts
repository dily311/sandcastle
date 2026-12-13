import { createIpcMemoryBackend } from "./memoryBackend";
import type { MemoryBackend, MemoryChapter, MemoryDiary, MemoryOpenItem, UsedMemoryRow } from "./types";

function createRequestId(): string {
	if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
		return crypto.randomUUID();
	}
	return `diary-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function sortDiaries(list: MemoryDiary[]): MemoryDiary[] {
	return [...list].sort((a, b) => {
		const pinDiff = Number(Boolean(b.pinned)) - Number(Boolean(a.pinned));
		if (pinDiff !== 0) return pinDiff;
		return b.day.localeCompare(a.day);
	});
}

export class MemoryStore {
	private backendFactory: () => MemoryBackend;
	private backend: MemoryBackend;
	private diaryLoadSeq = 0;
	private openLoadSeq = 0;
	private chapterLoadSeq = 0;
	private inFlightWrites = new Set<string>();
	private inFlightClosures = new Set<string>();

	pluginEnabled = $state(false);
	pluginLoaded = $state(false);

	diaries = $state<MemoryDiary[]>([]);
	diariesLoading = $state(false);
	writingKeys = $state<Record<string, boolean>>({});

	openItems = $state<MemoryOpenItem[]>([]);
	openItemsLoading = $state(false);
	closingIds = $state<Record<string, boolean>>({});

	chapters = $state<MemoryChapter[]>([]);
	chaptersLoading = $state(false);

	constructor(backend?: MemoryBackend | (() => MemoryBackend)) {
		this.backendFactory =
			typeof backend === "function" ? backend : backend ? () => backend : () => createIpcMemoryBackend();
		this.backend = this.backendFactory();
	}

	private writeKey(story: string, person: string): string {
		return `${story}:${person}`;
	}

	isWritingDiary(story: string, person: string): boolean {
		return Boolean(this.writingKeys[this.writeKey(story, person)]);
	}

	isClosingItem(id: string): boolean {
		return Boolean(this.closingIds[id]);
	}

	async loadPluginState(): Promise<boolean> {
		try {
			this.pluginEnabled = await this.backend.isMemoryEnabled();
		} catch {
			this.pluginEnabled = false;
		} finally {
			this.pluginLoaded = true;
		}
		return this.pluginEnabled;
	}

	async loadDiaries(story: string, person: string): Promise<MemoryDiary[]> {
		if (!story || !person) {
			this.diaries = [];
			return [];
		}
		const seq = ++this.diaryLoadSeq;
		this.diariesLoading = true;
		try {
			const rows = await this.backend.listDiaries(story, person);
			const sorted = sortDiaries(rows);
			if (seq === this.diaryLoadSeq) {
				this.diaries = sorted;
			}
			return sorted;
		} catch {
			if (seq === this.diaryLoadSeq) {
				this.diaries = [];
			}
			return [];
		} finally {
			if (seq === this.diaryLoadSeq) {
				this.diariesLoading = false;
			}
		}
	}

	async writeDiaryNow(story: string, person: string, day: string): Promise<MemoryDiary | null> {
		if (!story || !person || !day) return null;
		const key = this.writeKey(story, person);
		if (this.inFlightWrites.has(key)) return null;

		this.inFlightWrites.add(key);
		this.writingKeys = { ...this.writingKeys, [key]: true };
		const requestId = createRequestId();
		try {
			const created = await this.backend.writeDiaryNow(story, person, day, requestId);
			const flagged = created;
			const rest = this.diaries.filter(
				(d) => !(d.story === flagged.story && d.person === flagged.person && d.day === flagged.day),
			);
			this.diaries = sortDiaries([flagged, ...rest]);
			return flagged;
		} finally {
			this.inFlightWrites.delete(key);
			const next = { ...this.writingKeys };
			delete next[key];
			this.writingKeys = next;
		}
	}

	async editDiary(story: string, person: string, day: string, text: string): Promise<void> {
		await this.backend.editDiary(story, person, day, text);
		this.diaries = sortDiaries(
			this.diaries.map((d) =>
				d.story === story && d.person === person && d.day === day ? { ...d, text, edited: true } : d,
			),
		);
	}

	async pinDiary(story: string, person: string, day: string, pinned: boolean): Promise<void> {
		await this.backend.pinDiary(story, person, day, pinned);
		this.diaries = sortDiaries(
			this.diaries.map((d) =>
				d.story === story && d.person === person && d.day === day ? { ...d, pinned } : d,
			),
		);
	}

	async loadOpenItems(story: string, persona: string): Promise<MemoryOpenItem[]> {
		if (!story || !persona) {
			this.openItems = [];
			return [];
		}
		const seq = ++this.openLoadSeq;
		this.openItemsLoading = true;
		try {
			const rows = await this.backend.listOpenItems(story, persona);
			if (seq === this.openLoadSeq) {
				this.openItems = rows;
			}
			return rows;
		} catch {
			if (seq === this.openLoadSeq) {
				this.openItems = [];
			}
			return [];
		} finally {
			if (seq === this.openLoadSeq) {
				this.openItemsLoading = false;
			}
		}
	}

	async closeOpenItem(story: string, persona: string, id: string): Promise<void> {
		if (!story || !persona || !id || this.inFlightClosures.has(id)) return;
		this.inFlightClosures.add(id);
		this.closingIds = { ...this.closingIds, [id]: true };
		try {
			await this.backend.closeOpenItem(story, persona, id);
			this.openItems = this.openItems.filter((item) => item.id !== id);
		} finally {
			this.inFlightClosures.delete(id);
			const next = { ...this.closingIds };
			delete next[id];
			this.closingIds = next;
		}
	}

	async addMemoryNote(story: string, persona: string, people: string[], text: string): Promise<void> {
		const trimmed = text.trim();
		if (!story || !persona || !trimmed) return;
		await this.backend.addMemoryNote(story, persona, people, trimmed);
	}

	async loadChapters(story: string): Promise<MemoryChapter[]> {
		if (!story) {
			this.chapters = [];
			return [];
		}
		const seq = ++this.chapterLoadSeq;
		this.chaptersLoading = true;
		try {
			const rows = await this.backend.listChapters(story);
			if (seq === this.chapterLoadSeq) {
				this.chapters = rows;
			}
			return rows;
		} catch {
			if (seq === this.chapterLoadSeq) {
				this.chapters = [];
			}
			return [];
		} finally {
			if (seq === this.chapterLoadSeq) {
				this.chaptersLoading = false;
			}
		}
	}

	async splitChapter(story: string, seq: number, title: string): Promise<void> {
		const trimmed = title.trim();
		if (!story || !trimmed) return;
		await this.backend.splitChapter(story, seq, trimmed);
		await this.loadChapters(story);
	}

	async renameChapter(story: string, seq: number, title: string): Promise<void> {
		const trimmed = title.trim();
		if (!story || !trimmed) return;
		await this.backend.renameChapter(story, seq, trimmed);
		await this.loadChapters(story);
	}

	async usedMemory(story: string, seq: number): Promise<UsedMemoryRow[]> {
		return await this.backend.usedMemory(story, seq);
	}

	reset() {
		this.backend = this.backendFactory();
		this.pluginEnabled = false;
		this.pluginLoaded = false;
		this.diaries = [];
		this.diariesLoading = false;
		this.writingKeys = {};
		this.inFlightWrites.clear();
		this.openItems = [];
		this.openItemsLoading = false;
		this.closingIds = {};
		this.inFlightClosures.clear();
		this.chapters = [];
		this.chaptersLoading = false;
		this.diaryLoadSeq = 0;
		this.openLoadSeq = 0;
		this.chapterLoadSeq = 0;
	}
}

export function createMemoryStore(backend?: MemoryBackend | (() => MemoryBackend)): MemoryStore {
	return new MemoryStore(backend);
}

export const memoryStore = createMemoryStore();
