import type { Chapter, Diary, MemoryRow, OpenItem } from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import type { MemoryBackend, MemoryChapter, MemoryDiary, MemoryOpenItem, UsedMemoryRow } from "./types";

function mapDiary(raw: Diary): MemoryDiary {
	return {
		story: raw.story,
		person: raw.person,
		day: raw.day,
		text: raw.text,
		sourceKey: raw.sourceKey,
		pinned: raw.pinned,
		edited: raw.edited,
	};
}

function mapOpenItem(raw: OpenItem): MemoryOpenItem {
	const seq = Number(raw.seq);
	return {
		id: raw.id,
		text: raw.text,
		seq: Number.isFinite(seq) ? seq : 0,
		at: raw.at,
	};
}

function mapChapter(raw: Chapter): MemoryChapter {
	const seq = Number(raw.seq);
	return {
		story: raw.story,
		seq: Number.isFinite(seq) ? seq : 0,
		title: raw.title,
	};
}

function mapUsedMemory(raw: MemoryRow): UsedMemoryRow {
	return {
		id: raw.id,
		label: raw.label,
		reason: raw.reason,
		text: raw.text,
	};
}

export function createIpcMemoryBackend(overrides: Partial<MemoryBackend> = {}): MemoryBackend {
	const base: MemoryBackend = {
		async isMemoryEnabled(): Promise<boolean> {
			const plugins = await call(commands.listPlugins(), { silent: true });
			return plugins.some((p) => p.id === "memory" && p.enabled);
		},

		async listDiaries(story: string, person: string): Promise<MemoryDiary[]> {
			const rows = await call(commands.listDiaries(story, person), { silent: true });
			return rows.map(mapDiary);
		},

		async writeDiaryNow(
			story: string,
			person: string,
			day: string,
			requestId: string,
		): Promise<MemoryDiary> {
			const written = await call(commands.writeDiaryNow(story, person, day, requestId));
			return mapDiary(written);
		},

		async editDiary(story: string, person: string, day: string, text: string): Promise<void> {
			await call(commands.editDiary(story, person, day, text));
		},

		async pinDiary(story: string, person: string, day: string, pinned: boolean): Promise<void> {
			await call(commands.pinDiary(story, person, day, pinned));
		},

		async listOpenItems(story: string, persona: string): Promise<MemoryOpenItem[]> {
			const rows = await call(commands.listOpenItems(story, persona), { silent: true });
			return rows.map(mapOpenItem);
		},

		async closeOpenItem(story: string, persona: string, id: string): Promise<void> {
			await call(commands.closeOpenItem(story, persona, id));
		},

		async addMemoryNote(story: string, persona: string, people: string[], text: string): Promise<void> {
			await call(commands.addMemoryNote(story, persona, people, text));
		},

		async listChapters(story: string): Promise<MemoryChapter[]> {
			const rows = await call(commands.chapters(story), { silent: true });
			return rows.map(mapChapter).sort((a, b) => a.seq - b.seq);
		},

		async splitChapter(story: string, seq: number, title: string): Promise<void> {
			await call(commands.splitChapter(story, String(seq), title));
		},

		async renameChapter(story: string, seq: number, title: string): Promise<void> {
			await call(commands.renameChapter(story, String(seq), title));
		},

		async usedMemory(story: string, seq: number): Promise<UsedMemoryRow[]> {
			const rows = await call(commands.usedMemory(story, String(seq)), { silent: true });
			return rows.map(mapUsedMemory);
		},
	};

	return { ...base, ...overrides };
}
