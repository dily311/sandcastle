import type { EventRecordV1_Serialize as StoryEvent, ReadAnnotationV1_Serialize as Annotation, commands as Commands } from "$/lib/bindings";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

export interface Bookmark {
	id: string;
	seq: string;
	/** The words that were picked. Empty when the whole entry is meant. */
	text: string;
	color: MarkColor;
}
export const markColors = ["pink", "yellow", "green", "sky", "purple"] as const;
export type MarkColor = (typeof markColors)[number];
const LONGEST = 600;

/** Bookmarks of each story, kept as the reading marks of the person who reads it. */
export function createMarks(commands: typeof Commands) {
	let known = $state.raw(new Map<string, Bookmark[]>());
	const of = (story: string) => known.get(story) ?? [];
	const keep = (story: string, marks: Bookmark[]) => (known = new Map(known).set(story, marks.toSorted((a, b) => Number(BigInt(a.seq) - BigInt(b.seq)))));
	const read = (a: Annotation): Bookmark => ({ id: a.id, seq: a.eventSeq, text: a.note, color: markColors.find(c => c === a.color) ?? "yellow" });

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
		async add(storyId: string, viewerId: string, event: Pick<StoryEvent, "seq">, text = ""): Promise<Bookmark | null> {
			try {
				const saved = await commands.readAnnotationUpsertV1({ storyId, viewerId, eventSeq: event.seq, kind: "bookmark", note: text.slice(0, LONGEST), color: "yellow" });
				keep(storyId, [...of(storyId), read(saved)]);
				return read(saved);
			} catch (error) {
				showError(t("error.save"), error);
				return null;
			}
		},
		async recolor(storyId: string, viewerId: string, { id, seq, text }: Bookmark, color: MarkColor) {
			try {
				const saved = await commands.readAnnotationUpsertV1({ id, storyId, viewerId, eventSeq: seq, kind: "bookmark", note: text, color });
				keep(storyId, of(storyId).map(b => (b.id === id ? read(saved) : b)));
			} catch (error) {
				showError(t("error.save"), error);
			}
		},
		async remove(storyId: string, viewerId: string, id: string) {
			try {
				await commands.readAnnotationDeleteV1({ storyId, viewerId, annotationId: id });
				keep(storyId, of(storyId).filter(b => b.id !== id));
			} catch (error) {
				showError(t("error.delete"), error);
			}
		},
	};
}
