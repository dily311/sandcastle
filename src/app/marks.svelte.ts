import type { EventRecordV1_Serialize as StoryEvent, ReadAnnotationV1_Serialize as Annotation, commands as Commands } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

export interface Bookmark {
	id: string;
	seq: string;
	/** The words that were picked. Empty when the whole entry is meant. */
	text: string;
}
const LONGEST = 600;

/** Bookmarks of each story, kept as the reading marks of the person who reads it. */
export function createMarks(commands: typeof Commands, fence: () => { expectedVisibilityEpoch: string | null; expectedRestoreGeneration: string | null } = () => ({ expectedVisibilityEpoch: null, expectedRestoreGeneration: null })) {
	let known = $state.raw(new Map<string, Bookmark[]>());
	const of = (story: string) => known.get(story) ?? [];
	const keep = (story: string, marks: Bookmark[]) => (known = new Map(known).set(story, marks.toSorted((a, b) => Number(BigInt(a.seq) - BigInt(b.seq)))));
	const read = (a: Annotation): Bookmark => ({ id: a.id, seq: a.eventSeq, text: a.note });

	return {
		of,
		async load(storyId: string, viewerId: string | null) {
			if (!viewerId) return;
			try {
				const { annotations } = await commands.readViewGetV1({ storyId, viewerId });
				keep(storyId, annotations.filter(a => a.kind === "bookmark").map(read));
			} catch (error) {
				showError(t("error.load"), error);
			}
		},
		async add(storyId: string, viewerId: string, event: Pick<StoryEvent, "seq">, text = "") {
			try {
				const saved = await commands.readAnnotationUpsertV1({ storyId, viewerId, eventSeq: event.seq, kind: "bookmark", note: text.slice(0, LONGEST), ...fence() });
				keep(storyId, [...of(storyId), read(saved)]);
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async remove(storyId: string, viewerId: string, id: string) {
			try {
				await commands.readAnnotationDeleteV1({ storyId, viewerId, annotationId: id, ...fence() });
				keep(storyId, of(storyId).filter(b => b.id !== id));
			} catch (error) {
				showError(t("error.delete"), error);
			}
		},
	};
}
