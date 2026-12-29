import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";
import { chapterNotesOf } from "../people";
import type { AppState } from "../state.svelte";

const without = <T>(all: Record<string, T>, seq: string) => Object.fromEntries(Object.entries(all).filter(([key]) => key !== seq));

async function write(app: AppState, work: () => Promise<unknown>) {
	try {
		await work();
	} catch (error) {
		showError(t("error.save"), error);
	}
	app.touch();
}
export const renameChapter = (app: AppState, story: Story, chapterSeq: string, newTitle: string) => write(app, () => app.commands.chapterRenameV1({ storyId: story.id, chapterSeq, newTitle, ...app.fence() }));
/** Joins a chapter to the one before it. What was kept about it goes too. */
export async function removeChapter(app: AppState, story: Story, seq: string) {
	await write(app, () => app.commands.chapterDeleteV1({ storyId: story.id, chapterSeq: seq, ...app.fence() }));
	const { summaries, banners } = chapterNotesOf(story);
	await app.patchStoryMeta(story.id, { chapters: { summaries: without(summaries, seq), banners: without(banners, seq) } });
}
export const removeBanner = (app: AppState, story: Story, seq: string) => {
	const notes = chapterNotesOf(story);
	return app.patchStoryMeta(story.id, { chapters: { ...notes, banners: without(notes.banners, seq) } });
};
