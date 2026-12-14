export interface MemoryDiary {
	story: string;
	person: string;
	day: string;
	text: string;
	sourceKey: string;
	pinned: boolean;
	edited: boolean;
}

export interface MemoryOpenItem {
	id: string;
	text: string;
	seq: number;
	at: string;
}

export interface MemoryChapter {
	story: string;
	seq: number;
	title: string;
}

export interface UsedMemoryRow {
	id: string;
	label: string;
	reason: string;
	text: string;
}

export type MemoryTabId = "diary" | "open" | "toc" | "tracker";

export interface MemoryBackend {
	isMemoryEnabled(): Promise<boolean>;
	listDiaries(story: string, person: string): Promise<MemoryDiary[]>;
	writeDiaryNow(story: string, person: string, day: string, requestId: string): Promise<MemoryDiary>;
	editDiary(story: string, person: string, day: string, text: string): Promise<void>;
	pinDiary(story: string, person: string, day: string, pinned: boolean): Promise<void>;
	listOpenItems(story: string, persona: string): Promise<MemoryOpenItem[]>;
	closeOpenItem(story: string, persona: string, id: string): Promise<void>;
	addMemoryNote(story: string, persona: string, people: string[], text: string): Promise<void>;
	listChapters(story: string): Promise<MemoryChapter[]>;
	splitChapter(story: string, seq: number, title: string): Promise<void>;
	renameChapter(story: string, seq: number, title: string): Promise<void>;
	usedMemory(story: string, seq: number): Promise<UsedMemoryRow[]>;
}
