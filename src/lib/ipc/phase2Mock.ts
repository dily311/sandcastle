import type {
	CacheDiagnosticV1_Serialize as CacheDiagnostic,
	EventRecordV1_Serialize as EventRecord,
	GenerateOutcomePayloadV1 as GenerateOutcomePayload,
	HeldDraftV1_Serialize as HeldDraft,
	IpcErrorV1,
	ProviderProfileV1_Deserialize as ProviderProfile,
	StartGenerateInputV1_Deserialize as StartGenerateInput,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as Task,
	TaskSnapshotV1_Serialize as Snapshot,
	commands,
} from "$/lib/bindings";
import phase2Golden from "../../../plans/contracts/phase2-v1.fixtures.json?raw";
import type { Phase1MockContext } from "./phase1Mock";

export interface Phase2Fixtures {
	startInput: StartGenerateInput;
	vertexProfile: ProviderProfile;
	models: string[];
	outcomes: {
		committed: Extract<GenerateOutcomePayload, { outcome: "committed" }>;
		heldDraft: Extract<GenerateOutcomePayload, { outcome: "heldDraft" }>;
	};
	heldDrafts: HeldDraft[];
	resolveResult: {
		draft: HeldDraft;
		committedEvent: EventRecord;
	};
	cacheDiagnostics: CacheDiagnostic[];
	errors: {
		secretMissing: IpcErrorV1;
		modelUnpriced: IpcErrorV1;
		providerAuthFailed: IpcErrorV1;
		providerHttpError: IpcErrorV1;
		providerStreamError: IpcErrorV1;
		heldDraftNotFound: IpcErrorV1;
		heldDraftAlreadyResolved: IpcErrorV1;
	};
}

export const phase2Fixtures: Phase2Fixtures = JSON.parse(phase2Golden);

type Phase2Commands = Pick<
	typeof commands,
	| "generateStartV1"
	| "generateListHeldDraftsV1"
	| "generateResolveHeldDraftV1"
	| "storyPendingDraftsV1"
	| "storyAckDraftV1"
	| "storyEligiblePartialRepliesV1"
	| "acceptPartialReplyV1"
	| "generateListCacheDiagnosticsV1"
	| "providerListModelsV1"
>;

export interface Phase2TaskBridge {
	snapshot: Snapshot;
	timers: Map<string, ReturnType<typeof setTimeout>>;
	idempotencyConflictError: IpcErrorV1;
	nextSerial: () => number;
	registerRunner: (requestId: string, runner: (task: Task) => void) => void;
	changed: (task: Task) => void;
	finish: (task: Task, status: "completed" | "failed" | "cancelled") => void;
	emit: (payload: TaskEvent) => void;
	schedule: () => void;
}

const nowMs = () => Date.now().toString();
const nextBig = (value: string) => (BigInt(value) + 1n).toString();

function normOpt(value: string | null | undefined): string | null {
	if (value === null || value === undefined) return null;
	const trimmed = value.trim();
	return trimmed.length > 0 ? trimmed : null;
}

function requireText(value: string | null | undefined, field: string): string {
	const trimmed = (value ?? "").trim();
	if (!trimmed) {
		throw { code: "VALIDATION_ERROR", message: `${field} must not be empty`, retryable: false } satisfies IpcErrorV1;
	}
	return trimmed;
}

function normalizeStartInput(input: StartGenerateInput) {
	const requestId = requireText(input.requestId, "requestId");
	const storyId = requireText(input.storyId, "storyId");
	const channel = requireText(input.channel, "channel");
	const profileId = requireText(input.profileId, "profileId");
	const speakerIds = [...new Set((input.speakerIds ?? []).map(s => s.trim()).filter(Boolean))];
	if (speakerIds.length === 0 && !input.narrator) {
		throw { code: "VALIDATION_ERROR", message: "speakerIds must contain at least one ID", retryable: false } satisfies IpcErrorV1;
	}
	const audienceIds = [...new Set((input.audienceIds ?? []).map(s => s.trim()).filter(Boolean))];
	const modelOverride = normOpt(input.modelOverride);
	const userMessageBody = normOpt(input.userMessageBody);
	const userActorId = normOpt(input.userActorId);
	const thinkingLevel = normOpt(input.thinkingLevel);
	const temperatureMilli = input.temperatureMilli ?? null;
	if (temperatureMilli !== null && (!Number.isInteger(temperatureMilli) || temperatureMilli < 0 || temperatureMilli > 2000)) {
		throw { code: "VALIDATION_ERROR", message: "temperatureMilli must be an integer in 0..=2000", retryable: false } satisfies IpcErrorV1;
	}
	return {
		narrator: input.narrator ?? null,
		attachments: input.attachments ?? [],
		place: normOpt(input.place),
		requestId,
		storyId,
		channel,
		profileId,
		modelOverride,
		speakerIds,
		audienceIds,
		userMessageBody,
		userActorId,
		groupSecretFilter: Boolean(input.groupSecretFilter),
		temperatureMilli,
		thinkingLevel,
	};
}

function fingerprintStart(input: ReturnType<typeof normalizeStartInput>): string {
	return JSON.stringify([
		input.storyId,
		input.channel,
		input.profileId,
		input.modelOverride,
		input.speakerIds,
		input.audienceIds,
		input.userMessageBody,
		input.userActorId,
		input.groupSecretFilter,
		input.temperatureMilli,
		input.thinkingLevel,
	]);
}

function pseudoHash(seed: string): string {
	let h1 = 0x811c9dc5;
	let h2 = 0x01000193;
	for (let i = 0; i < seed.length; i++) {
		const c = seed.charCodeAt(i);
		h1 = Math.imul(h1 ^ c, 0x01000193) >>> 0;
		h2 = Math.imul(h2 ^ (c + i), 0x85ebca6b) >>> 0;
	}
	return (h1.toString(16).padStart(8, "0") + h2.toString(16).padStart(8, "0")).repeat(4);
}

export function createPhase2MockHandlers(
	requireStoryReady: () => void,
	phase1: Phase1MockContext,
	bridge: Phase2TaskBridge,
): Phase2Commands {
	const heldDrafts: HeldDraft[] = structuredClone(phase2Fixtures.heldDrafts);
	const cacheDiagnostics: CacheDiagnostic[] = structuredClone(phase2Fixtures.cacheDiagnostics);
	const generateFingerprints = new Map<string, string>();
	/** What each generation was asked, to keep its stopped reply as it would have been written. */
	const asked = new Map<string, ReturnType<typeof normalizeStartInput>>();
	/** Stopped tries whose words were kept. Each is kept once. */
	const kept = new Set<string>();
	const stoppedReplies = (storyId: string, channel: string) =>
		bridge.snapshot.tasks
			.filter(t => t.taskType === "generate_v1" && t.scopeKey === `story:${storyId}:${channel}` && (t.status === "failed" || t.status === "cancelled" || t.status === "interrupted"))
			.flatMap(t => {
				const attempt = t.attempts.at(-1);
				return attempt?.checkpointText && !kept.has(attempt.id) ? [{ attemptId: attempt.id, taskId: t.id, requestId: t.requestId, storyId, channel, mode: "reply", text: attempt.checkpointText, targetEventSeq: null, createdAtMs: t.createdAtMs }] : [];
			});
	let draftSerial = 1;
	let diagSerial = 1;

	function requireProfile(profileId: string): ProviderProfile {
		const id = requireText(profileId, "profileId");
		const profile = phase1.getProfile(id);
		if (!profile) {
			throw {
				code: "PROVIDER_PROFILE_NOT_FOUND",
				message: `Provider profile ${id} not found`,
				retryable: false,
			} satisfies IpcErrorV1;
		}
		return profile;
	}

	function runGeneration(
		task: Task,
		input: ReturnType<typeof normalizeStartInput>,
		model: string,
		snapshotSeq: bigint,
		forceConflict: boolean,
	) {
		const attemptId = "gen-attempt-" + bridge.nextSerial();
		task.status = "running";
		task.version = nextBig(task.version);
		task.activeAttemptId = attemptId;
		task.hasUnresolvedEffect = true;
		const attempt = {
			id: attemptId,
			taskId: task.id,
			attemptNo: task.attempts.length + 1,
			status: "running" as const,
			dispatchState: "may_have_dispatched" as const,
			checkpointSeq: "0",
			checkpointText: null as string | null,
			startedAtMs: nowMs(),
			finishedAtMs: null as string | null,
			error: null,
		};
		task.attempts.push(attempt);
		bridge.changed(task);

		const promptTag = input.userMessageBody ? ` ("${input.userMessageBody.slice(0, 28)}")` : "";
		const chunks = [
			`[${model}] `,
			`Responding in #${input.channel}${promptTag} `,
			`— ready to continue the scene.`,
		];
		/** Models that reason do so before the first word. */
		const thought = input.userMessageBody?.includes("생각") ? "They asked to think. So a pause comes first." : "";

		let idx = 0;
		const tick = () => {
			if (task.activeAttemptId !== attemptId) return;
			if (idx < chunks.length) {
				attempt.checkpointText = (attempt.checkpointText ?? "") + chunks[idx++];
				attempt.checkpointSeq = nextBig(attempt.checkpointSeq);
				const progress = {
					taskId: task.id,
					attemptId,
					progressSeq: attempt.checkpointSeq,
					current: idx,
					total: chunks.length,
					cumulativeText: attempt.checkpointText,
					reasoning: thought,
				};
				bridge.snapshot.activeProgress = bridge.snapshot.activeProgress.filter(p => p.taskId !== task.id);
				bridge.snapshot.activeProgress.push(progress);
				bridge.changed(task);
				bridge.emit({ kind: "progressUpdated", databaseId: bridge.snapshot.databaseId, progress });
				bridge.timers.set(task.id, setTimeout(tick, 20));
				return;
			}

			const fullText = attempt.checkpointText ?? "";
			const story = phase1.getStory(input.storyId);
			const epoch = story?.cacheEpoch ?? "1";
			const prefixHash = pseudoHash(`${input.storyId}:${epoch}:${input.groupSecretFilter}:${input.speakerIds.join(",")}`);
			const prevDiag = cacheDiagnostics.find(d => d.storyId === input.storyId);
			const breakReason = prevDiag && prevDiag.epoch !== epoch ? "epoch_changed" : null;
			const diagEntry: CacheDiagnostic = {
				id: `diag-${++diagSerial}`,
				storyId: input.storyId,
				epoch,
				prefixHash,
				prefixTokens: 2400,
				dynamicTokens: 180 + Math.max(0, fullText.length),
				actualCachedTokens: breakReason ? 0 : 2048,
				cacheWriteTokens: breakReason ? 2400 : null,
				breakReason,
				inputTokens: 2580 + fullText.length,
				createdAtMs: nowMs(),
			};
			cacheDiagnostics.unshift(diagEntry);

			const currentSeq = phase1.tipSeqOf(input.storyId);
			const hasConflict = forceConflict || currentSeq > snapshotSeq;
			const settledMicrousd = model.includes("3.8-flash") ? "412" : "0";

			if (hasConflict) {
				const draftId = `draft-${String(++draftSerial).padStart(3, "0")}`;
				const draft: HeldDraft = {
					id: draftId,
					attemptId,
					storyId: input.storyId,
					channel: input.channel,
					actorId: input.narrator ? null : input.speakerIds[0],
					audienceIds: input.audienceIds.length > 0 ? input.audienceIds : input.speakerIds,
					content: fullText,
					conflictReason: "channel_advanced",
					snapshotSeq: snapshotSeq.toString(),
					currentSeq: currentSeq.toString(),
					status: "pending",
					createdAtMs: nowMs(),
					resolvedAtMs: null,
					actionMode: "reply",
					targetEventSeq: null,
					originalSwipeIndex: null,
				};
				heldDrafts.unshift(draft);
				const outcome: GenerateOutcomePayload = {
					outcome: "heldDraft",
					draftId,
					conflictReason: draft.conflictReason,
					settledMicrousd,
					prefixHash,
				};
				task.resultText = JSON.stringify(outcome);
			} else {
				const eventUid = `gen:${attemptId}`;
				const committed = phase1.appendInternalEvent({
					storyId: input.storyId,
					place: input.place,
					uid: eventUid,
					channel: input.channel,
					kind: "message",
					actorId: input.narrator ? null : input.speakerIds[0],
					body: fullText,
					metaJson: JSON.stringify({ ...(thought && { reasoning: { text: thought, ms: 4000 } }), written: { model: input.modelOverride ?? "fake-v1", ms: 9700 } }),
					audienceIds: input.audienceIds.length > 0 ? input.audienceIds : input.speakerIds,
				});
				const outcome: GenerateOutcomePayload = {
					outcome: "committed",
					eventUid,
					eventSeq: committed.seq,
					settledMicrousd,
					prefixHash,
				};
				task.resultText = JSON.stringify(outcome);
			}

			bridge.finish(task, "completed");
		};

		bridge.timers.set(task.id, setTimeout(tick, 20));
	}

	return {
		generateStartV1: async rawInput => {
			requireStoryReady();
			const input = normalizeStartInput(rawInput);

			const existing = bridge.snapshot.tasks.find(t => t.requestId === input.requestId);
			const fp = fingerprintStart(input);
			if (existing) {
				const originalFp = generateFingerprints.get(input.requestId);
				if (!originalFp || originalFp !== fp) {
					throw structuredClone(bridge.idempotencyConflictError);
				}
				return { task: structuredClone(existing), deduplicated: true };
			}

			const story = phase1.getStory(input.storyId);
			if (!story) {
				throw { code: "STORY_NOT_FOUND", message: `Story ${input.storyId} not found`, retryable: false } satisfies IpcErrorV1;
			}
			const profile = requireProfile(input.profileId);
			if (profile.providerKind !== "fake" && !phase1.hasSecret(profile.id)) {
				throw structuredClone(phase2Fixtures.errors.secretMissing);
			}

			const model = input.modelOverride ?? profile.defaultModel;
			if (input.userMessageBody !== null) {
				const userAudience = input.audienceIds.length > 0 ? input.audienceIds : input.speakerIds;
				phase1.appendInternalEvent({
					storyId: input.storyId,
					uid: `user:${input.requestId}`,
					channel: input.channel,
					kind: "message",
					actorId: input.userActorId,
					body: input.userMessageBody,
					place: input.place,
					metaJson: input.attachments.length ? JSON.stringify({ attachments: input.attachments }) : undefined,
					audienceIds: userAudience,
				});
			}

			const snapshotSeq = phase1.tipSeqOf(input.storyId);
			const forceConflict = Boolean(input.userMessageBody?.includes("[conflict]"));
			generateFingerprints.set(input.requestId, fp);

			const task: Task = {
				id: "mock-gen-" + bridge.nextSerial(),
				requestId: input.requestId,
				taskType: "generate_v1",
				scopeKey: `story:${input.storyId}:${input.channel}`,
				specVersion: 1,
				status: "pending",
				version: "1",
				activeAttemptId: null,
				hasUnresolvedEffect: false,
				resultText: null,
				error: null,
				attempts: [],
				createdAtMs: nowMs(),
				updatedAtMs: nowMs(),
				keepEligibility: null,
			};
			asked.set(task.id, input);
			bridge.registerRunner(input.requestId, t => runGeneration(t, input, model, snapshotSeq, forceConflict));
			bridge.snapshot.tasks.unshift(task);
			bridge.changed(task);
			bridge.schedule();
			return { task: structuredClone(task), deduplicated: false };
		},

		generateListHeldDraftsV1: async (storyId, includeResolved) => {
			requireStoryReady();
			const id = requireText(storyId, "storyId");
			return structuredClone(
				heldDrafts.filter(d => d.storyId === id && (includeResolved || d.status === "pending")),
			);
		},

		generateResolveHeldDraftV1: async (draftId, action) => {
			requireStoryReady();
			const id = requireText(draftId, "draftId");
			const draft = heldDrafts.find(d => d.id === id);
			if (!draft) {
				throw structuredClone(phase2Fixtures.errors.heldDraftNotFound);
			}
			if (draft.status !== "pending") {
				throw structuredClone(phase2Fixtures.errors.heldDraftAlreadyResolved);
			}
			const ts = nowMs();
			if (action === "discard") {
				draft.status = "discarded";
				draft.resolvedAtMs = ts;
				return { draft: structuredClone(draft), committedEvent: null };
			}
			const committedEvent = phase1.appendInternalEvent({
				storyId: draft.storyId,
				uid: `draft:${draft.id}`,
				channel: draft.channel,
				kind: "message",
				actorId: draft.actorId,
				body: draft.content,
				audienceIds: draft.audienceIds,
			});
			draft.status = "committed";
			draft.resolvedAtMs = ts;
			return { draft: structuredClone(draft), committedEvent: structuredClone(committedEvent) };
		},

		storyPendingDraftsV1: async (storyId, channel) => {
			requireStoryReady();
			requireText(storyId, "storyId");
			requireText(channel, "channel");
			return [];
		},

		storyAckDraftV1: async requestId => {
			requireStoryReady();
			requireText(requestId, "requestId");
			throw { code: "DRAFT_NOT_FOUND", message: "No paid draft waits under this request", retryable: false } satisfies IpcErrorV1;
		},

		storyEligiblePartialRepliesV1: async (storyId, channel) => {
			requireStoryReady();
			return stoppedReplies(requireText(storyId, "storyId"), requireText(channel, "channel"));
		},

		acceptPartialReplyV1: async attemptId => {
			requireStoryReady();
			const id = requireText(attemptId, "attemptId");
			const task = bridge.snapshot.tasks.find(t => t.attempts.at(-1)?.id === id);
			const input = task && asked.get(task.id);
			const text = task?.attempts.at(-1)?.checkpointText;
			if (!task || !input || !text || kept.has(id) || !(task.status === "failed" || task.status === "cancelled" || task.status === "interrupted")) {
				throw { code: "PARTIAL_REPLY_NOT_FOUND", message: "No stopped reply waits under this try", retryable: false } satisfies IpcErrorV1;
			}
			kept.add(id);
			task.keepEligibility = null;
			bridge.changed(task);
			const event = phase1.appendInternalEvent({
				storyId: input.storyId,
				uid: `keep:${id}`,
				channel: input.channel,
				kind: "message",
				actorId: input.narrator ? null : input.speakerIds[0],
				body: text,
				audienceIds: input.audienceIds.length > 0 ? input.audienceIds : input.speakerIds,
			});
			return { event: structuredClone(event), resultJson: JSON.stringify({ outcome: "committed", eventUid: event.uid, eventSeq: event.seq }) };
		},

		generateListCacheDiagnosticsV1: async (storyId, limit) => {
			requireStoryReady();
			const id = requireText(storyId, "storyId");
			return structuredClone(
				cacheDiagnostics
					.filter(d => d.storyId === id)
					.slice(0, Math.max(0, limit)),
			);
		},

		providerListModelsV1: async profileId => {
			requireStoryReady();
			const profile = requireProfile(profileId);
			if (profile.providerKind === "fake") {
				return ["fake-v1"];
			}
			if (!phase1.hasSecret(profile.id)) {
				throw structuredClone(phase2Fixtures.errors.secretMissing);
			}
			if (profile.providerKind === "vertex") {
				return structuredClone(phase2Fixtures.models);
			}
			return [profile.defaultModel];
		},
	};
}
