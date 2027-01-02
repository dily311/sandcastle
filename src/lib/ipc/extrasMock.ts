import type {
	CastMemberV1,
	ChapterAutoSplitInputV1_Deserialize,
	ChapterAutoSplitResultV1,
	ChapterDeleteInputV1,
	ChapterMarkerV1,
	ChapterRenameInputV1,
	ChapterSplitInputV1,
	ChapterSplitResultV1,
	EventRecordV1_Serialize,
	GlobalSearchHitV1_Serialize,
	GlobalSearchInputV1_Deserialize,
	SnsCreateCommentInputV1_Deserialize,
	SnsCreatePostInputV1_Deserialize,
	SnsFeedPostV1_Serialize,
	SnsListFeedInputV1_Deserialize,
	SnsReactInputV1_Deserialize,
	TavernExportBundleInputV1_Deserialize,
	TavernExportCharacterInputV1_Deserialize,
	TavernExportResultV1,
	TrashEntityKindV1,
	TrashItemV1,
	TrashPurgeInputV1_Deserialize,
	TrashPurgeResultV1,
	commands,
} from "$/lib/bindings";

type ExtrasCommands = Pick<
	typeof commands,
	| "storySearchGlobalV1"
	| "trashListV1"
	| "trashRestoreV1"
	| "trashPurgeV1"
	| "tavernExportCharacterV1"
	| "tavernExportLorebookV1"
	| "tavernExportBundleV1"
	| "storyListCastV1"
	| "storyCastsV1"
	| "storyAddCastMemberV1"
	| "storyRemoveCastMemberV1"
	| "surfaceSnsPostV1"
	| "surfaceSnsCommentV1"
	| "surfaceSnsReactV1"
	| "surfaceSnsListFeedV1"
	| "chapterListV1"
	| "chapterSplitV1"
	| "chapterRenameV1"
	| "chapterDeleteV1"
	| "chapterAutoSplitV1"
>;

function makeMockEvent(
	storyId: string,
	seq: number,
	channel: string,
	kind: string,
	actorId: string | null,
	body: string,
	audienceIds: string[],
	metaJson = "{}",
): EventRecordV1_Serialize {
	const now = Date.now().toString();
	return {
		storyId,
		ownerStoryId: storyId,
		seq: seq.toString(),
		uid: `mock-ev-${storyId}-${seq}`,
		originUid: `mock-ev-${storyId}-${seq}`,
		atMs: now,
		realAtMs: now,
		channel,
		kind,
		actorId,
		actorName: actorId,
		place: null,
		body,
		audienceIds,
		metaJson,
		deleted: false,
		purged: false,
		rev: "1",
	};
}

function encodeBase64Utf8(text: string): string {
	const bytes = new TextEncoder().encode(text);
	let binary = "";
	for (const b of bytes) binary += String.fromCharCode(b);
	return btoa(binary);
}

export function createExtrasMockHandlers(
	requireStoryReady: () => void,
	phase1: import("./phase1Mock").Phase1MockContext,
	pictures: Pick<typeof commands, "blobListImagesV1" | "blobDeleteV1">,
	imageReferences: (includeDeleted: boolean) => Promise<string>,
): ExtrasCommands {
	const castByStory = new Map<string, CastMemberV1[]>();
	const list = async (retention: number | null = null): Promise<TrashItemV1[]> =>
		(await phase1.handlers.storyListPeopleV1(true)).flatMap(p => {
			if (!p.deletedAtMs || p.name === "[Purged]") return [];
			const after = Number(p.deletedAtMs) + (retention ?? 30) * 86400000;
			return [{ entityKind: "person", id: p.id, label: p.name, deletedAtMs: p.deletedAtMs, purgeAfterMs: String(after), expired: after <= Date.now() }];
		});
	const snsPostsByStory = new Map<string, SnsFeedPostV1_Serialize[]>();
	const chaptersByStory = new Map<string, ChapterMarkerV1[]>();
	let seqCounter = 100;

	return {
		storySearchGlobalV1: async (_input: GlobalSearchInputV1_Deserialize): Promise<GlobalSearchHitV1_Serialize[]> => {
			requireStoryReady();
			return [];
		},
		trashListV1: async (_retentionDays: number | null): Promise<TrashItemV1[]> => {
			requireStoryReady();
			return list(_retentionDays);
		},
		trashRestoreV1: async (entityKind: TrashEntityKindV1, id: string): Promise<null> => {
			requireStoryReady();
			if (entityKind === "person") phase1.trashPerson(id, true);
			return null;
		},
		trashPurgeV1: async (input: TrashPurgeInputV1_Deserialize): Promise<TrashPurgeResultV1> => {
			requireStoryReady();
			const trash = await list(input.scope === "expired" ? input.retentionDays ?? null : null);
			const candidates = new Set<string>();
			let purgedStories = 0;
			let purgedPeople = 0;
			let purgedLibraryItems = 0;
			for (let i = trash.length - 1; i >= 0; i--) {
				const item = trash[i];
				const match =
					input.scope === "all" ||
					(input.scope === "items"
						? input.items.some(x => x.entityKind === item.entityKind && x.id === item.id)
						: item.expired);
				if (!match) continue;
				if (item.entityKind === "story") purgedStories++;
				else if (item.entityKind === "person") {
					const person = phase1.getPerson(item.id);
					for (const hash of JSON.stringify([person?.cardJson, person?.metaJson]).match(/[0-9a-f]{64}/g) ?? []) candidates.add(hash);
					phase1.trashPerson(item.id, false);
					purgedPeople++;
				}
				else purgedLibraryItems++;
			}
			if (candidates.size) {
				const refs = await imageReferences(true);
				for (const { sha256 } of await pictures.blobListImagesV1()) {
					if (candidates.has(sha256) && !refs.includes(sha256)) await pictures.blobDeleteV1(sha256);
				}
			}
			return {
				purgedStories,
				purgedPeople,
				purgedLibraryItems,
				scrubbedReferencedPeople: 0,
				skipped: input.scope === "items" ? input.items.length - purgedStories - purgedPeople - purgedLibraryItems : 0,
			};
		},
		tavernExportCharacterV1: async (input: TavernExportCharacterInputV1_Deserialize): Promise<TavernExportResultV1> => {
			requireStoryReady();
			const isPng = input.format === "png_v2" || input.format === "png_v3";
			const payload = JSON.stringify({ spec: "chara_card_v3", spec_version: "3.0", data: { name: input.personId } });
			return {
				fileName: `${input.personId}.${isPng ? "png" : "json"}`,
				mimeType: isPng ? "image/png" : "application/json",
				payloadBase64: encodeBase64Utf8(payload),
				sizeBytes: payload.length,
			};
		},
		tavernExportLorebookV1: async (libraryItemId: string): Promise<TavernExportResultV1> => {
			requireStoryReady();
			const payload = JSON.stringify({ entries: {} });
			return {
				fileName: `${libraryItemId}.lorebook.json`,
				mimeType: "application/json",
				payloadBase64: encodeBase64Utf8(payload),
				sizeBytes: payload.length,
			};
		},
		tavernExportBundleV1: async (input: TavernExportBundleInputV1_Deserialize): Promise<TavernExportResultV1> => {
			requireStoryReady();
			const payload = JSON.stringify({
				format: "sandcastle_tavern_bundle_v1",
				formatVersion: 1,
				personId: input.personId,
				lorebookIds: input.lorebookIds,
			});
			return {
				fileName: `${input.personId}.sandcastle-bundle.json`,
				mimeType: "application/json",
				payloadBase64: encodeBase64Utf8(payload),
				sizeBytes: payload.length,
			};
		},
		storyCastsV1: async () => {
			requireStoryReady();
			return [...castByStory].map(([storyId, cast]) => ({ storyId, personIds: cast.filter(c => c.kind !== "persona").map(c => c.personId) }));
		},
		storyListCastV1: async (storyId: string): Promise<CastMemberV1[]> => {
			requireStoryReady();
			return structuredClone(castByStory.get(storyId) ?? []);
		},
		storyAddCastMemberV1: async (storyId: string, personId: string): Promise<CastMemberV1[]> => {
			requireStoryReady();
			const list = castByStory.get(storyId) ?? [];
			if (!list.some(c => c.personId === personId)) {
				list.push({
					personId,
					name: personId,
					kind: "character",
					addedAtMs: Date.now().toString(),
				});
				castByStory.set(storyId, list);
			}
			return structuredClone(list);
		},
		storyRemoveCastMemberV1: async (storyId: string, personId: string): Promise<CastMemberV1[]> => {
			requireStoryReady();
			const next = (castByStory.get(storyId) ?? []).filter(c => c.personId !== personId);
			castByStory.set(storyId, next);
			return structuredClone(next);
		},
		surfaceSnsPostV1: async (input: SnsCreatePostInputV1_Deserialize): Promise<EventRecordV1_Serialize> => {
			requireStoryReady();
			const seq = ++seqCounter;
			const event = makeMockEvent(
				input.storyId,
				seq,
				input.channel,
				"sns_post",
				input.actorId,
				input.body,
				input.audienceIds,
			);
			const list = snsPostsByStory.get(input.storyId) ?? [];
			list.unshift({
				event,
				tags: input.tags ?? [],
				repostOfSeq: input.repostOfSeq ?? null,
				reactions: [],
				comments: [],
			});
			snsPostsByStory.set(input.storyId, list);
			return structuredClone(event);
		},
		surfaceSnsCommentV1: async (input: SnsCreateCommentInputV1_Deserialize): Promise<EventRecordV1_Serialize> => {
			requireStoryReady();
			const seq = ++seqCounter;
			const event = makeMockEvent(
				input.storyId,
				seq,
				input.channel,
				"sns_comment",
				input.actorId,
				input.body,
				input.audienceIds,
			);
			const post = (snsPostsByStory.get(input.storyId) ?? []).find(p => p.event.seq === input.parentEventSeq);
			if (post) {
				post.comments.push({ event, parentEventSeq: input.parentEventSeq });
			}
			return structuredClone(event);
		},
		surfaceSnsReactV1: async (input: SnsReactInputV1_Deserialize): Promise<EventRecordV1_Serialize> => {
			requireStoryReady();
			const post = (snsPostsByStory.get(input.storyId) ?? []).find(p => p.event.seq === input.postSeq);
			if (post) {
				let bucket = post.reactions.find(r => r.reaction === input.reaction);
				if (!bucket) {
					bucket = { reaction: input.reaction, actorIds: [input.actorId] };
					post.reactions.push(bucket);
				} else if (bucket.actorIds.includes(input.actorId)) {
					bucket.actorIds = bucket.actorIds.filter(a => a !== input.actorId);
					if (bucket.actorIds.length === 0) {
						post.reactions = post.reactions.filter(r => r.reaction !== input.reaction);
					}
				} else {
					bucket.actorIds.push(input.actorId);
				}
				return structuredClone(post.event);
			}
			return makeMockEvent(input.storyId, Number(input.postSeq) || 1, "feed", "sns_post", input.actorId, "", [
				input.actorId,
			]);
		},
		surfaceSnsListFeedV1: async (input: SnsListFeedInputV1_Deserialize): Promise<SnsFeedPostV1_Serialize[]> => {
			requireStoryReady();
			return structuredClone((snsPostsByStory.get(input.storyId) ?? []).slice(0, input.limit ?? 50));
		},
		chapterListV1: async (storyId: string, _viewerIds: string[]): Promise<ChapterMarkerV1[]> => {
			requireStoryReady();
			return structuredClone(chaptersByStory.get(storyId) ?? []);
		},
		chapterSplitV1: async (input: ChapterSplitInputV1): Promise<ChapterSplitResultV1> => {
			requireStoryReady();
			const seq = ++seqCounter;
			const chapter: ChapterMarkerV1 = {
				seq: seq.toString(),
				uid: `mock-ch-${seq}`,
				title: input.title,
				afterSeq: input.afterSeq,
				atMs: Date.now().toString(),
				autoGenerated: false,
			};
			const list = chaptersByStory.get(input.storyId) ?? [];
			list.push(chapter);
			chaptersByStory.set(input.storyId, list);
			return { chapter: structuredClone(chapter), expiredShortTermCount: 0 };
		},
		chapterRenameV1: async (input: ChapterRenameInputV1): Promise<ChapterMarkerV1> => {
			requireStoryReady();
			const list = chaptersByStory.get(input.storyId) ?? [];
			const found = list.find(c => c.seq === input.chapterSeq);
			if (found) {
				found.title = input.newTitle;
				return structuredClone(found);
			}
			return {
				seq: input.chapterSeq,
				uid: `mock-ch-${input.chapterSeq}`,
				title: input.newTitle,
				afterSeq: input.chapterSeq,
				atMs: Date.now().toString(),
				autoGenerated: false,
			};
		},
		chapterDeleteV1: async (input: ChapterDeleteInputV1): Promise<null> => {
			requireStoryReady();
			const list = (chaptersByStory.get(input.storyId) ?? []).filter(c => c.seq !== input.chapterSeq);
			chaptersByStory.set(input.storyId, list);
			return null;
		},
		chapterAutoSplitV1: async (_input: ChapterAutoSplitInputV1_Deserialize): Promise<ChapterAutoSplitResultV1> => {
			requireStoryReady();
			return { chapters: [], expiredShortTermCount: 0 };
		},
	};
}
