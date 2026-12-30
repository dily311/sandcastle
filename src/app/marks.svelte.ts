import type { EventRecordV1_Serialize as StoryEvent, ReadAnnotationV1_Serialize as Annotation, commands as Commands } from "$/lib/bindings";
import { getStorageNamespace } from "$/lib/storageNamespace";
import { t } from "$/i18n/index.svelte";
import { showError } from "$/ui/notices.svelte";

export interface Bookmark {
	id: string;
	seq: string;
	/** The words that were picked. Empty when the whole entry is meant. */
	text: string;
}

export interface MarksScope {
	namespace: string;
	personaEpoch: number;
}

const LONGEST = 600;

/** Reader-scoped bookmarks keyed by `${storageNamespace}::${personaEpoch}::${viewerId}::${storyId}`. */
export function createMarks(
	commands: typeof Commands,
	fence: () => { expectedVisibilityEpoch: string | null; expectedRestoreGeneration: string | null } = () => ({
		expectedVisibilityEpoch: null,
		expectedRestoreGeneration: null,
	}),
	scope: () => MarksScope = () => ({ namespace: getStorageNamespace(), personaEpoch: 0 }),
) {
	let known = $state.raw(new Map<string, Bookmark[]>());
	let epochGen = 0;
	let reqSeq = 0;
	const latestReq = new Map<string, number>();

	const keyOf = (storyId: string, viewerId: string | null | undefined): string | null => {
		if (!viewerId) return null;
		const { namespace, personaEpoch } = scope();
		return `${namespace}::${personaEpoch}::${viewerId}::${storyId}`;
	};
	const sortMarks = (marks: Bookmark[]) => marks.toSorted((a, b) => Number(BigInt(a.seq) - BigInt(b.seq)));
	const keep = (key: string, marks: Bookmark[]) => {
		known = new Map(known).set(key, sortMarks(marks));
	};
	const read = (a: Annotation): Bookmark => ({ id: a.id, seq: a.eventSeq, text: a.note });

	const of = (storyId: string, viewerId?: string | null): Bookmark[] => {
		const key = keyOf(storyId, viewerId);
		return key ? (known.get(key) ?? []) : [];
	};

	const turnOver = () => {
		epochGen++;
		latestReq.clear();
		known = new Map();
	};

	return {
		of,
		turnOver,
		async load(storyId: string, viewerId: string | null) {
			const key = keyOf(storyId, viewerId);
			if (!viewerId || !key) return;
			const myEpochGen = epochGen;
			const myReq = ++reqSeq;
			latestReq.set(key, myReq);
			try {
				const annotations = await commands.readAnnotationsListV1(storyId, viewerId, "bookmark");
				if (myEpochGen !== epochGen || latestReq.get(key) !== myReq || keyOf(storyId, viewerId) !== key) return;
				keep(key, annotations.filter(a => a.kind === "bookmark").map(read));
			} catch (error) {
				if (myEpochGen !== epochGen || latestReq.get(key) !== myReq) return;
				showError(t("error.load"), error);
			}
		},
		async add(storyId: string, viewerId: string | null, event: Pick<StoryEvent, "seq">, text = "") {
			const key = keyOf(storyId, viewerId);
			if (!viewerId || !key) return;
			const myEpochGen = epochGen;
			try {
				const saved = await commands.readAnnotationUpsertV1({
					storyId,
					viewerId,
					eventSeq: event.seq,
					kind: "bookmark",
					note: text.slice(0, LONGEST),
					...fence(),
				});
				if (myEpochGen !== epochGen || keyOf(storyId, viewerId) !== key) return;
				const current = (known.get(key) ?? []).filter(b => b.id !== saved.id);
				keep(key, [...current, read(saved)]);
			} catch (error) {
				if (myEpochGen !== epochGen) return;
				showError(t("error.save"), error);
			}
		},
		async remove(storyId: string, viewerId: string | null, id: string) {
			const key = keyOf(storyId, viewerId);
			if (!viewerId || !key) return;
			const myEpochGen = epochGen;
			try {
				await commands.readAnnotationDeleteV1({ storyId, viewerId, annotationId: id, ...fence() });
				if (myEpochGen !== epochGen || keyOf(storyId, viewerId) !== key) return;
				keep(key, (known.get(key) ?? []).filter(b => b.id !== id));
			} catch (error) {
				if (myEpochGen !== epochGen) return;
				showError(t("error.delete"), error);
			}
		},
	};
}
