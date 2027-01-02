import { stripTags } from "$/app/side/moments";
import type {
	commands,
	IpcErrorV1,
	StoryAssistantAnswerV1_Serialize as Answer,
	StoryAssistantEvidenceV1_Serialize as Evidence,
	StoryAssistantPreviewV1_Serialize as Preview,
	StoryAssistantSearchResultV1_Serialize as SearchResult,
	StoryAssistantSessionV1 as Session,
	TaskRecordV1_Serialize as Task,
} from "$/lib/bindings";

type AssistantCommands = Pick<
	typeof commands,
	| "storyAssistantOpenV1"
	| "storyAssistantSearchV1"
	| "storyAssistantPreviewV1"
	| "storyAssistantStartV1"
	| "storyAssistantResultV1"
	| "storyAssistantCancelV1"
	| "storyAssistantClearV1"
>;

interface MockSearch {
	result: SearchResult;
	includeMemories: boolean;
	question: string;
}

interface MockPreview {
	preview: Preview;
	sessionId: string;
	searchId: string;
	storyId: string;
	cutoffSeq: string;
	consumedBy: string | null;
}

const PROSE_KINDS = new Set(["user", "assistant", "talk", "narrator"]);

function err(code: string, message = code): IpcErrorV1 {
	return { code, message, retryable: false };
}

function cleanText(raw: string): string {
	return stripTags(raw)
		.replace(/<[^>]*>/g, "")
		.replace(/\s+/g, " ")
		.trim();
}

export function createAssistantMockHandlers(
	requireStoryReady: () => void,
	engine: () => Omit<typeof commands, keyof AssistantCommands>,
	submitCustomTask: (args: {
		requestId: string;
		taskType: string;
		scopeKey: string;
		onRun: (task: Task) => void;
	}) => { task: Task; deduplicated: boolean },
): AssistantCommands {
	let serial = 0;
	const sessions = new Map<string, Session>();
	const closed = new Set<string>();
	const searches = new Map<string, MockSearch>();
	const previews = new Map<string, MockPreview>();
	const answers = new Map<string, { sessionId: string; answer: Answer }>();
	const requestOwners = new Map<string, string>();

	function buildPreview(
		sessionId: string,
		searchId: string,
		storyId: string,
		cutoffSeq: string,
		items: Evidence[],
		selectedIds: string[],
		profileId: string | null,
		modelOverride: string | null,
	): Preview {
		const valid = selectedIds.filter(id => items.some(i => i.id === id));
		const picked = items.filter(i => valid.includes(i.id));
		const tokens = picked.reduce((acc, it) => acc + it.estimatedTokens, 120);
		let blockReason: string | null = null;
		if (picked.length === 0) blockReason = "NO_EVIDENCE_SELECTED";
		else if (picked.length > 12) blockReason = "ASSISTANT_EXCERPT_LIMIT";
		else if (tokens > 6000) blockReason = "ASSISTANT_TOKEN_LIMIT";

		const previewId = `mock-asst-preview-${++serial}`;
		const resolvedProfileId = profileId ?? "mock-profile";
		const resolvedModel = modelOverride ?? "mock-model";
		const preview: Preview = {
			previewId,
			searchId,
			selectedEvidenceIds: picked.map(i => i.id),
			selectedCount: picked.length,
			maxExcerpts: 12,
			estimatedInputTokens: tokens,
			maxInputTokens: 6000,
			effectiveMaxOutputTokens: 800,
			resolvedProfileId,
			resolvedProviderKind: "fake",
			resolvedProviderTarget: "",
			resolvedCredentialDigest: "mock-cred-digest",
			resolvedModel,
			modelLabel: `Mock · ${resolvedModel}`,
			canonicalPromptDigest: `mock-prompt-${previewId}`,
			pricingDigest: "mock-pricing-digest",
			estimatedMicrousd: blockReason ? null : "1200",
			priceUnknown: false,
			canSend: blockReason === null,
			blockReason,
		};
		previews.set(previewId, {
			preview,
			sessionId,
			searchId,
			storyId,
			cutoffSeq,
			consumedBy: null,
		});
		return preview;
	}

	return {
		storyAssistantOpenV1: async storyId => {
			requireStoryReady();
			const stories = await engine().storyListV1(false);
			if (!stories.some(s => s.id === storyId)) throw err("STORY_NOT_FOUND");
			const sessionId = `mock-asst-session-${++serial}`;
			const session: Session = { sessionId, storyId };
			sessions.set(sessionId, session);
			return session;
		},

		storyAssistantSearchV1: async input => {
			requireStoryReady();
			if (closed.has(input.sessionId)) throw err("STALE_SCOPE");
			const session = sessions.get(input.sessionId);
			if (!session || session.storyId !== input.storyId) throw err("STALE_SCOPE");
			const stories = await engine().storyListV1(false);
			const story = stories.find(s => s.id === input.storyId);
			if (!story) throw err("STORY_NOT_FOUND");

			const cutoff = BigInt(input.cutoffSeq);
			const page = await engine().storyTimelinePageV1({ storyId: input.storyId, channel: "scene", limit: 500 });
			const q = input.question.trim().toLowerCase();
			const tokens = q.split(/\s+/).filter(w => w.length >= 2);
			const visible = page.events.filter(
				e => !e.deleted && !e.purged && e.channel === "scene" && PROSE_KINDS.has(e.kind) && BigInt(e.seq) <= cutoff,
			);
			const matched = visible.filter(e => {
				const body = cleanText(e.body).toLowerCase();
				return !tokens.length || tokens.some(w => body.includes(w));
			});
			const items: Evidence[] = matched.map((e, idx) => {
				const text = cleanText(e.body);
				return {
					id: `E${idx + 1}`,
					kind: "scene",
					chapterSeq: "0",
					chapterTitle: "도입",
					seq: e.seq,
					number: idx + 1,
					endSeq: null,
					eventUid: e.uid,
					eventRev: e.rev,
					actorId: e.actorId,
					speakerName: e.actorName,
					ownerId: null,
					ownerName: null,
					storyDate: null,
					text,
					estimatedTokens: Math.max(20, Math.ceil(text.length / 2)),
					selectedByDefault: idx < 12,
				};
			});
			const searchId = `mock-asst-search-${++serial}`;
			const defaultPreview =
				input.includeMemories && items.length > 0
					? buildPreview(
							input.sessionId,
							searchId,
							input.storyId,
							input.cutoffSeq,
							items,
							items.filter(i => i.selectedByDefault).map(i => i.id),
							(input.profileId ?? null),
							(input.modelOverride ?? null),
						)
					: null;
			const result: SearchResult = {
				searchId,
				sessionId: input.sessionId,
				storyId: input.storyId,
				storyTitle: story.title,
				branchLabel: story.parentId ? story.title : null,
				cutoffSeq: input.cutoffSeq,
				cutoffNumber: visible.length || null,
				totalCandidates: visible.length,
				items,
				defaultPreview,
				visibilityEpoch: input.expectedVisibilityEpoch ?? "1",
				restoreGeneration: input.expectedRestoreGeneration ?? "1",
			};
			searches.set(searchId, { result, includeMemories: input.includeMemories, question: input.question });
			return structuredClone(result);
		},

		storyAssistantPreviewV1: async input => {
			requireStoryReady();
			if (closed.has(input.sessionId)) throw err("STALE_SCOPE");
			const session = sessions.get(input.sessionId);
			const found = searches.get(input.searchId);
			if (!session || !found || found.result.sessionId !== input.sessionId || found.result.storyId !== input.storyId) {
				throw err("STALE_SCOPE");
			}
			const preview = buildPreview(
				input.sessionId,
				input.searchId,
				input.storyId,
				found.result.cutoffSeq,
				found.result.items,
				input.selectedEvidenceIds,
				(input.profileId ?? null),
				(input.modelOverride ?? null),
			);
			return structuredClone(preview);
		},

		storyAssistantStartV1: async input => {
			requireStoryReady();
			if (closed.has(input.sessionId)) throw err("STALE_SCOPE");
			const found = searches.get(input.searchId);
			const prev = previews.get(input.previewId);
			if (!found || found.result.sessionId !== input.sessionId) throw err("STALE_SCOPE");
			if (!found.includeMemories) throw err("VALIDATION_ERROR");
			if (!prev || prev.sessionId !== input.sessionId || prev.searchId !== input.searchId) throw err("STALE_PREVIEW");
			const reqId = input.requestId.trim();
			if (!reqId) throw err("VALIDATION_ERROR");
			if (prev.consumedBy && prev.consumedBy !== reqId) throw err("STALE_PREVIEW");
			prev.consumedBy = reqId;
			requestOwners.set(reqId, input.sessionId);

			const cited = found.result.items.filter(i => input.selectedEvidenceIds.includes(i.id));
			const submitted = submitCustomTask({
				requestId: `assistant:${reqId}`,
				taskType: "story_assistant_v1",
				scopeKey: `assistant:${input.storyId}:${input.sessionId}`,
				onRun: task => {
					const sentences = cited.slice(0, 2).map(it => ({
						text: it.text,
						certainty: (it.actorId ? "unverified" : "fact") as "fact" | "unverified",
						evidenceIds: [it.id],
					}));
					answers.set(reqId, {
						sessionId: input.sessionId,
						answer: {
							requestId: reqId,
							taskId: task.id,
							sessionId: input.sessionId,
							storyId: input.storyId,
							cutoffSeq: input.cutoffSeq,
							outcome: {
								kind: "answered",
								sentences,
								citedEvidence: cited,
							},
							settledMicrousd: input.expectedEstimatedMicrousd,
							inputTokens: prev.preview.estimatedInputTokens,
							outputTokens: 64,
						},
					});
				},
			});
			return submitted;
		},

		storyAssistantResultV1: async (sessionId, requestId) => {
			requireStoryReady();
			if (closed.has(sessionId) || !sessions.has(sessionId)) throw err("STALE_SCOPE");
			const owner = requestOwners.get(requestId);
			if (owner && owner !== sessionId) throw err("STALE_SCOPE");
			const found = answers.get(requestId);
			if (!found) return null;
			if (found.sessionId !== sessionId) throw err("STALE_SCOPE");
			return structuredClone(found.answer);
		},

		storyAssistantCancelV1: async (sessionId, taskId, expectedVersion) => {
			requireStoryReady();
			if (closed.has(sessionId) || !sessions.has(sessionId)) throw err("STALE_SCOPE");
			return engine().taskCancelV1(taskId, expectedVersion);
		},

		storyAssistantClearV1: async sessionId => {
			requireStoryReady();
			sessions.delete(sessionId);
			closed.add(sessionId);
			for (const [k, v] of searches) if (v.result.sessionId === sessionId) searches.delete(k);
			for (const [k, v] of previews) if (v.sessionId === sessionId) previews.delete(k);
			for (const [k, v] of answers) if (v.sessionId === sessionId) answers.delete(k);
			for (const [k, v] of requestOwners) if (v === sessionId) requestOwners.delete(k);
			return null;
		},
	};
}
