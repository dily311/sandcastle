import type { PromptInfo } from "$/ipc/bindings";
import { call, commands } from "$shared/ipc/client";

export type PromptEntry = PromptInfo;

export interface MemoryProfileBackend {
	getMemoryProfile(): Promise<string | null>;
	setMemoryProfile(profile: string): Promise<void>;
}

export interface PromptsBackend {
	listPrompts(): Promise<PromptEntry[]>;
	setPromptOverride(key: string, value: string): Promise<void>;
	resetPromptOverride(key: string): Promise<void>;
}

export interface BackfillEstimateRow {
	id: string;
	storyId: string;
	storyTitle: string;
	kind: string;
	person: string | null;
	personName: string | null;
	period: string;
	estimatedCostUsd: number;
	raw?: unknown;
}

export interface MemoryBackfillBackend {
	hasStories(): Promise<boolean>;
	estimate(): Promise<BackfillEstimateRow[]>;
	run(rows: BackfillEstimateRow[]): Promise<void>;
}

export function createIpcMemoryProfileBackend(): MemoryProfileBackend {
	return {
		async getMemoryProfile(): Promise<string | null> {
			return await call(commands.getMemoryProfile(), { silent: true });
		},
		async setMemoryProfile(profile: string): Promise<void> {
			await call(commands.setMemoryProfile(profile));
		},
	};
}

export function createIpcPromptsBackend(): PromptsBackend {
	return {
		async listPrompts(): Promise<PromptEntry[]> {
			return await call(commands.listPrompts(), { silent: true });
		},
		async setPromptOverride(key: string, value: string): Promise<void> {
			await call(commands.setPromptOverride(key, value));
		},
		async resetPromptOverride(key: string): Promise<void> {
			await call(commands.resetPromptOverride(key));
		},
	};
}

export function createIpcMemoryBackfillBackend(): MemoryBackfillBackend {
	return {
		async hasStories(): Promise<boolean> {
			try {
				const stories = await call(commands.listStories(), { silent: true });
				return stories.length > 0;
			} catch {
				return false;
			}
		},
		async estimate(): Promise<BackfillEstimateRow[]> {
			const [stories, people] = await Promise.all([
				call(commands.listStories(), { silent: true }),
				call(commands.listPeople(), { silent: true }),
			]);
			const names = new Map(people.map((p) => [p.id, p.name]));
			const perStory = await Promise.all(
				stories.map(async (story) => {
					const rows = await call(commands.memoryBackfillEstimate(story.id), { silent: true });
					return rows.map((row) => ({
						id: row.id,
						storyId: story.id,
						storyTitle: story.title,
						kind: row.kind,
						person: row.person,
						personName: names.get(row.person) ?? null,
						period: row.period,
						estimatedCostUsd: row.estimatedCostUsd ?? 0,
						raw: row,
					}));
				}),
			);
			return perStory.flat();
		},
		async run(rows: BackfillEstimateRow[]): Promise<void> {
			const byStory = new Map<string, string[]>();
			for (const row of rows) byStory.set(row.storyId, [...(byStory.get(row.storyId) ?? []), row.id]);
			for (const [story, selection] of byStory) {
				await call(commands.memoryBackfill(story, selection, crypto.randomUUID()));
			}
		},
	};
}
