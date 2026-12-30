import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import type { MenuItem } from "$/ui/Menu.svelte";
import { showError } from "$/ui/notices.svelte";
import { pick } from "../files";
import { chapterNotesOf, type ChapterNotes } from "../people";
import type { AppState } from "../state.svelte";

/** What came before the first chapter. It is no event of its own, so its name is kept with the story. */
export const OPENING = "0";
interface Chapter {
	seq: string;
	title: string;
}
const without = <T>(all: Record<string, T>, seq: string) => Object.fromEntries(Object.entries(all).filter(([key]) => key !== seq));

async function write(app: AppState, work: () => Promise<unknown>) {
	try {
		await work();
	} catch (error) {
		showError(t("error.save"), error);
	}
	app.touch();
}
/** Read anew, because something else may have been kept since the story was shown. */
function keep(app: AppState, story: Story, change: (notes: ChapterNotes) => Partial<ChapterNotes>) {
	const notes = chapterNotesOf(app.story(story.id) ?? story);
	return app.patchStoryMeta(story.id, { chapters: { ...notes, ...change(notes) } });
}
export const chapterName = (story: Story, { seq, title }: Chapter) => title || (seq === OPENING && chapterNotesOf(story).opening) || t("chapters.opening");
export const renameChapter = (app: AppState, story: Story, chapterSeq: string, newTitle: string) =>
	chapterSeq === OPENING ? keep(app, story, () => ({ opening: newTitle })) : write(app, () => app.commands.chapterRenameV1({ storyId: story.id, chapterSeq, newTitle, ...app.fence() }));
/** `afterSeq` is the entry before the first one of the new chapter. */
export const startChapter = (app: AppState, story: Story, afterSeq: string, title: string) =>
	write(app, () => app.commands.chapterSplitV1({ storyId: story.id, afterSeq, title, audienceIds: [...new Set([story.personaId, ...app.castOf(story.id)].filter(id => id !== null))], ...app.fence() }));
/** Joins a chapter to the one before it. What was kept about it goes too. */
async function removeChapter(app: AppState, story: Story, seq: string) {
	await write(app, () => app.commands.chapterDeleteV1({ storyId: story.id, chapterSeq: seq, ...app.fence() }));
	await keep(app, story, ({ summaries, banners }) => ({ summaries: without(summaries, seq), banners: without(banners, seq) }));
}
async function chooseBanner(app: AppState, story: Story, seq: string) {
	const [file] = await pick("image/*", false);
	const sha = file && (await app.savePicture(file, { moving: true }));
	if (sha) await keep(app, story, ({ banners }) => ({ banners: { ...banners, [seq]: sha } }));
}
/** Takes a picture away from every chapter it stands on. */
export async function forgetPicture(app: AppState, story: Story, sha: string) {
	if (Object.values(chapterNotesOf(story).banners).includes(sha)) await keep(app, story, ({ banners }) => ({ banners: Object.fromEntries(Object.entries(banners).filter(([, own]) => own !== sha)) }));
}
/** What an entry is called in the contents. Without a name it shows its own words. */
export const labelEntry = (app: AppState, story: Story, seq: string, label: string | null) => keep(app, story, ({ labels }) => ({ labels: label === null ? without(labels, seq) : { ...labels, [seq]: label } }));

/** What can be done with a chapter, in the contents and at its head. */
export function chapterMenu(app: AppState, story: Story, seq: string, rename: () => void): MenuItem[] {
	const banner = chapterNotesOf(story).banners[seq];
	return [
		{ label: t("chapters.rename"), icon: "edit", run: rename },
		{ label: t(banner ? "chapters.changeBanner" : "chapters.addBanner"), icon: "image", run: () => void chooseBanner(app, story, seq) },
		...(banner ? [{ label: t("chapters.noBanner"), icon: "close" as const, run: () => void keep(app, story, ({ banners }) => ({ banners: without(banners, seq) })) }] : []),
		...(seq === OPENING ? [] : [{ label: t("chapters.remove"), icon: "trash" as const, danger: true, separated: true, run: () => void removeChapter(app, story, seq) }]),
	];
}
