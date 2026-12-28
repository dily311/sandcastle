import type {
	CharacterMemoryV1 as CharacterMemory,
	IpcErrorV1,
	MemoryArcItemV1 as MemoryArcItem,
	MemoryCompressOutcomePayloadV1 as MemoryCompressOutcomePayload,
	MemoryExtractOutcomePayloadV1 as MemoryExtractOutcomePayload,
	MemoryRecallPreviewInputV1_Deserialize as MemoryRecallPreviewInput,
	MemoryRecallPreviewV1 as MemoryRecallPreview,
	MemorySummariesV1 as MemorySummaries,
	MemorySummaryItemV1 as MemorySummaryItem,
	MemoryWatermarkV1 as MemoryWatermark,
	StartMemoryCompressInputV1_Deserialize as StartMemoryCompressInput,
	StartMemoryExtractInputV1_Deserialize as StartMemoryExtractInput,
	TaskRecordV1_Serialize as Task,
	UpsertCharacterMemoryInputV1_Deserialize as UpsertCharacterMemoryInput,
	UsedMemoryRefV1 as UsedMemoryRef,
	commands,
} from "$/lib/bindings";
import phase4Golden from "../../../plans/contracts/phase4-v1.fixtures.json?raw";
import type { Phase1MockContext } from "./phase1Mock";
import type { Phase2TaskBridge } from "./phase2Mock";

export interface Phase4Fixtures {
	extractInput: StartMemoryExtractInput;
	compressInput: StartMemoryCompressInput;
	upsertCharacterMemoryInput: UpsertCharacterMemoryInput;
	characterMemories: CharacterMemory[];
	summaries: MemorySummaries;
	usedMemories: UsedMemoryRef[];
	watermark: MemoryWatermark;
	recallPreviewInput: MemoryRecallPreviewInput;
	recallPreview: MemoryRecallPreview;
	extractOutcome: MemoryExtractOutcomePayload;
	compressOutcome: MemoryCompressOutcomePayload;
	errors: {
		memoryExtractParseError: IpcErrorV1;
		memorySourceChanged: IpcErrorV1;
		memoryNothingToCompress: IpcErrorV1;
	};
}

export const phase4Fixtures: Phase4Fixtures = JSON.parse(phase4Golden);

type Phase4Commands = Pick<
	typeof commands,
	| "memoryExtractStartV1"
	| "memoryCompressStartV1"
	| "memoryUpsertCharacterMemoryV1"
	| "memoryListCharacterMemoriesV1"
	| "memoryListSummariesV1"
	| "memoryGetUsedForEventV1"
	| "memoryGetWatermarkV1"
	| "memoryRecallPreviewV1"
>;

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

function dedupeIds(ids: string[] | null | undefined): string[] {
	return [...new Set((ids ?? []).map(s => s.trim()).filter(Boolean))];
}

function parseNonNegativeSeq(raw: string, field: string): bigint {
	const trimmed = raw.trim();
	if (!/^\d+$/.test(trimmed)) {
		throw { code: "VALIDATION_ERROR", message: `${field} must be a non-negative integer string`, retryable: false } satisfies IpcErrorV1;
	}
	return BigInt(trimmed);
}

function tokenizeQuery(text: string | null | undefined): string[] {
	if (!text) return [];
	return text
		.toLowerCase()
		.split(/[^a-z0-9가-힣_]+/i)
		.filter(t => t.length >= 2);
}

function overlapScore(haystack: string, tokens: string[]): number {
	if (tokens.length === 0) return 0;
	const lower = haystack.toLowerCase();
	let score = 0;
	for (const token of tokens) {
		if (lower.includes(token)) score++;
	}
	return score;
}

function estimateTokens(text: string): number {
	return Math.max(1, Math.ceil(text.length / 4));
}

function pseudoHash16(seed: string): string {
	let h1 = 0x811c9dc5;
	let h2 = 0x01000193;
	for (let i = 0; i < seed.length; i++) {
		const c = seed.charCodeAt(i);
		h1 = Math.imul(h1 ^ c, 0x01000193) >>> 0;
		h2 = Math.imul(h2 ^ (c + i), 0x85ebca6b) >>> 0;
	}
	return h1.toString(16).padStart(8, "0") + h2.toString(16).padStart(8, "0");
}

function watermarkKey(storyId: string, channel: string): string {
	return `${storyId}::${channel}`;
}

function usedKey(storyId: string, eventSeq: string): string {
	return `${storyId}::${eventSeq}`;
}

export function createPhase4MockHandlers(
	requireStoryReady: () => void,
	phase1: Phase1MockContext,
	bridge: Phase2TaskBridge,
): Phase4Commands {
	const characterMemories: CharacterMemory[] = structuredClone(phase4Fixtures.characterMemories);
	const episodes: Array<MemorySummaryItem & { storyId: string }> = phase4Fixtures.summaries.episodes.map(ep => ({
		...structuredClone(ep),
		storyId: phase4Fixtures.summaries.storyId,
	}));
	const arcs: Array<MemoryArcItem & { storyId: string }> = phase4Fixtures.summaries.arcs.map(arc => ({
		...structuredClone(arc),
		storyId: phase4Fixtures.summaries.storyId,
	}));
	const arcBlocks: Array<MemorySummaryItem & { storyId: string; arcId: string }> = phase4Fixtures.summaries.arcBlocks.map(blk => ({
		...structuredClone(blk),
		storyId: phase4Fixtures.summaries.storyId,
		arcId: phase4Fixtures.summaries.arcs[0]?.id ?? "arc-001",
	}));

	const watermarks = new Map<string, MemoryWatermark>([
		[
			watermarkKey(phase4Fixtures.watermark.storyId, phase4Fixtures.watermark.channel),
			structuredClone(phase4Fixtures.watermark),
		],
	]);

	const usedByEvent = new Map<string, UsedMemoryRef[]>([
		[usedKey("story-root", "2"), structuredClone(phase4Fixtures.usedMemories)],
	]);

	const requestFingerprints = new Map<string, string>();
	const compressedSignatures = new Map<string, { arcId: string; blockId: string }>();

	let memSerial = 1;
	let epSerial = 1;
	let arcSerial = 1;
	let blkSerial = 1;
	let revSerial = 10;

	function getOrCreateWatermark(storyId: string, channel: string): MemoryWatermark {
		const key = watermarkKey(storyId, channel);
		let wm = watermarks.get(key);
		if (!wm) {
			wm = {
				storyId,
				channel,
				lastExtractedSeq: "0",
				lastCompressedSeq: "0",
				staleCount: 0,
			};
			watermarks.set(key, wm);
		}
		return wm;
	}

	function stripEpisode(ep: MemorySummaryItem & { storyId: string }): MemorySummaryItem {
		const { storyId: _storyId, ...rest } = ep;
		return structuredClone(rest);
	}

	function stripArc(arc: MemoryArcItem & { storyId: string }): MemoryArcItem {
		const { storyId: _storyId, ...rest } = arc;
		return structuredClone(rest);
	}

	function stripArcBlock(blk: MemorySummaryItem & { storyId: string; arcId: string }): MemorySummaryItem {
		const { storyId: _storyId, arcId: _arcId, ...rest } = blk;
		return structuredClone(rest);
	}

	function checkStoryExists(storyId: string) {
		const story = phase1.getStory(storyId);
		if (!story) {
			throw { code: "STORY_NOT_FOUND", message: `Story ${storyId} not found`, retryable: false } satisfies IpcErrorV1;
		}
		return story;
	}

	function runExtractTask(
		task: Task,
		input: {
			storyId: string;
			channel: string;
			startSeq: string;
			endSeq: string;
			includeEpisode: boolean;
		},
	) {
		const attemptId = "ext-attempt-" + bridge.nextSerial();
		task.status = "running";
		task.version = nextBig(task.version);
		task.activeAttemptId = attemptId;
		task.attempts.push({
			id: attemptId,
			taskId: task.id,
			attemptNo: task.attempts.length + 1,
			status: "running",
			dispatchState: "not_dispatched",
			checkpointSeq: "0",
			checkpointText: null,
			startedAtMs: nowMs(),
			finishedAtMs: null,
			error: null,
		});
		bridge.changed(task);

		bridge.timers.set(
			task.id,
			setTimeout(() => {
				if (task.activeAttemptId !== attemptId) return;
				const wm = getOrCreateWatermark(input.storyId, input.channel);
				if (BigInt(input.endSeq) > BigInt(wm.lastExtractedSeq)) {
					wm.lastExtractedSeq = input.endSeq;
				}

				let writtenEpisode = false;
				if (input.includeEpisode) {
					const lineage = `ep:${input.channel}:${input.startSeq}-${input.endSeq}`;
					const exists = episodes.some(ep => ep.storyId === input.storyId && ep.lineageId === lineage);
					if (!exists) {
						const timeline = phase1.getTimelineSnapshot(input.storyId);
						const rangeEvents = timeline.events.filter(
							ev => BigInt(ev.seq) >= BigInt(input.startSeq) && BigInt(ev.seq) <= BigInt(input.endSeq),
						);
						const witnesses =
							rangeEvents.length > 0
								? rangeEvents.reduce<string[]>(
										(acc, ev) => acc.filter(id => ev.audienceIds.includes(id)),
										[...rangeEvents[0].audienceIds],
									)
								: ["person-me", "person-yuna"];
						episodes.push({
							storyId: input.storyId,
							id: `ep-${String(++epSerial).padStart(3, "0")}`,
							kind: "episode",
							lineageId: lineage,
							startSeq: input.startSeq,
							endSeq: input.endSeq,
							title: `Episode #${input.startSeq}-${input.endSeq}`,
							summary: `Extracted summary for ${input.channel} seq ${input.startSeq}-${input.endSeq}.`,
							storyDate: "2026-12-20",
							witnessIds: witnesses.length > 0 ? witnesses : ["person-me", "person-yuna"],
							status: "active",
							pinned: false,
							userOverride: false,
							suppressed: false,
						});
						writtenEpisode = true;
					}
				}

				const outcome: MemoryExtractOutcomePayload = {
					storyId: input.storyId,
					channel: input.channel,
					startSeq: input.startSeq,
					endSeq: input.endSeq,
					writtenShortTerm: 1,
					writtenWorldFacts: 1,
					writtenBeliefs: 2,
					writtenCharacterMemories: 1,
					writtenEpisode,
					skippedUserOverrides: 0,
					skippedOlderWrites: 0,
					droppedInvalidOwner: 0,
					droppedItems: 0,
					settledMicrousd: "120",
				};
				task.resultText = JSON.stringify(outcome);
				bridge.finish(task, "completed");
			}, 15),
		);
	}

	function runCompressTask(
		task: Task,
		input: {
			storyId: string;
			channel: string | null;
			tier: number;
			startSeq: string;
			endSeq: string;
		},
	) {
		const attemptId = "cmp-attempt-" + bridge.nextSerial();
		task.status = "running";
		task.version = nextBig(task.version);
		task.activeAttemptId = attemptId;
		task.attempts.push({
			id: attemptId,
			taskId: task.id,
			attemptNo: task.attempts.length + 1,
			status: "running",
			dispatchState: "not_dispatched",
			checkpointSeq: "0",
			checkpointText: null,
			startedAtMs: nowMs(),
			finishedAtMs: null,
			error: null,
		});
		bridge.changed(task);

		bridge.timers.set(
			task.id,
			setTimeout(() => {
				if (task.activeAttemptId !== attemptId) return;
				const chScope = input.channel ?? "*";
				const sourceEpisodes = episodes.filter(
					ep =>
						ep.storyId === input.storyId &&
						!ep.suppressed &&
						BigInt(ep.startSeq) >= BigInt(input.startSeq) &&
						BigInt(ep.endSeq) <= BigInt(input.endSeq),
				);
				const sourceKey = [
					input.storyId,
					chScope,
					input.tier,
					input.startSeq,
					input.endSeq,
					sourceEpisodes.map(e => e.id).join(","),
				].join("::");

				const existing = compressedSignatures.get(sourceKey);
				let createdBlocks = 0;
				let reusedBlocks = 0;
				let settledMicrousd = "0";

				if (existing) {
					reusedBlocks = 1;
					settledMicrousd = "0";
				} else {
					const arcId = `arc-${String(++arcSerial).padStart(3, "0")}`;
					const blockId = `blk-${String(++blkSerial).padStart(3, "0")}`;
					const witnesses =
						sourceEpisodes.length > 0
							? sourceEpisodes[0].witnessIds
							: ["person-me", "person-yuna"];
					const arcTitle = `Arc T${input.tier} #${input.startSeq}-${input.endSeq}`;
					arcs.push({
						storyId: input.storyId,
						id: arcId,
						lineageId: `arc:t${input.tier}:${chScope}:${input.startSeq}-${input.endSeq}`,
						tier: input.tier,
						startSeq: input.startSeq,
						endSeq: input.endSeq,
						startDate: "2026-11-20",
						endDate: "2026-12-20",
						title: arcTitle,
						status: "active",
						pinned: false,
						userOverride: false,
						suppressed: false,
					});
					arcBlocks.push({
						storyId: input.storyId,
						arcId,
						id: blockId,
						kind: "arc_block",
						lineageId: `blk:t${input.tier}:${chScope}:${input.startSeq}-${input.endSeq}:${pseudoHash16(sourceKey)}`,
						startSeq: input.startSeq,
						endSeq: input.endSeq,
						title: `Compressed T${input.tier} #${input.startSeq}-${input.endSeq}`,
						summary: `Witness-scoped arc block covering ${chScope} seq ${input.startSeq}-${input.endSeq}.`,
						storyDate: "2026-12-20",
						witnessIds: [...witnesses],
						status: "active",
						pinned: false,
						userOverride: false,
						suppressed: false,
					});
					compressedSignatures.set(sourceKey, { arcId, blockId });
					createdBlocks = 1;
					settledMicrousd = "85";
				}

				const wmChannel = input.channel ?? "scene";
				const wm = getOrCreateWatermark(input.storyId, wmChannel);
				if (BigInt(input.endSeq) > BigInt(wm.lastCompressedSeq)) {
					wm.lastCompressedSeq = input.endSeq;
				}

				const outcome: MemoryCompressOutcomePayload = {
					storyId: input.storyId,
					tier: input.tier,
					startSeq: input.startSeq,
					endSeq: input.endSeq,
					createdBlocks,
					reusedBlocks,
					settledMicrousd,
				};
				task.resultText = JSON.stringify(outcome);
				bridge.finish(task, "completed");
			}, 15),
		);
	}

	return {
		memoryExtractStartV1: async rawInput => {
			requireStoryReady();
			const requestId = requireText(rawInput.requestId, "requestId");
			const storyId = requireText(rawInput.storyId, "storyId");
			const channel = requireText(rawInput.channel, "channel");
			const profileId = requireText(rawInput.profileId, "profileId");
			const modelOverride = normOpt(rawInput.modelOverride);
			const startSeq = normOpt(rawInput.startSeq) ?? "1";
			const endSeq = normOpt(rawInput.endSeq) ?? (phase1.tipSeqOf(storyId) || 1n).toString();
			parseNonNegativeSeq(startSeq, "startSeq");
			parseNonNegativeSeq(endSeq, "endSeq");

			const fp = JSON.stringify(["extract", storyId, channel, profileId, modelOverride, startSeq, endSeq, Boolean(rawInput.includeEpisode)]);
			const existing = bridge.snapshot.tasks.find(t => t.requestId === requestId);
			if (existing) {
				if (requestFingerprints.get(requestId) !== fp) {
					throw structuredClone(bridge.idempotencyConflictError);
				}
				return { task: structuredClone(existing), deduplicated: true };
			}

			checkStoryExists(storyId);
			requestFingerprints.set(requestId, fp);

			const task: Task = {
				id: "mock-mem-ext-" + bridge.nextSerial(),
				requestId,
				taskType: "memory_extract_v1",
				scopeKey: `story:${storyId}:${channel}`,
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
			bridge.registerRunner(requestId, t =>
				runExtractTask(t, { storyId, channel, startSeq, endSeq, includeEpisode: Boolean(rawInput.includeEpisode) }),
			);
			bridge.snapshot.tasks.unshift(task);
			bridge.changed(task);
			bridge.schedule();
			return { task: structuredClone(task), deduplicated: false };
		},

		memoryCompressStartV1: async rawInput => {
			requireStoryReady();
			const requestId = requireText(rawInput.requestId, "requestId");
			const storyId = requireText(rawInput.storyId, "storyId");
			const channel = normOpt(rawInput.channel);
			const profileId = requireText(rawInput.profileId, "profileId");
			const modelOverride = normOpt(rawInput.modelOverride);
			const titleHint = normOpt(rawInput.titleHint);
			const tier = Math.floor(rawInput.tier);
			if (tier !== 2 && tier !== 3) {
				throw { code: "VALIDATION_ERROR", message: "tier must be 2 or 3", retryable: false } satisfies IpcErrorV1;
			}
			const startBig = parseNonNegativeSeq(rawInput.startSeq, "startSeq");
			const endBig = parseNonNegativeSeq(rawInput.endSeq, "endSeq");
			if (startBig > endBig) {
				throw { code: "VALIDATION_ERROR", message: "startSeq must be <= endSeq", retryable: false } satisfies IpcErrorV1;
			}
			const startSeq = startBig.toString();
			const endSeq = endBig.toString();

			const fp = JSON.stringify(["compress", storyId, channel, tier, startSeq, endSeq, profileId, modelOverride, titleHint]);
			const existing = bridge.snapshot.tasks.find(t => t.requestId === requestId);
			if (existing) {
				if (requestFingerprints.get(requestId) !== fp) {
					throw structuredClone(bridge.idempotencyConflictError);
				}
				return { task: structuredClone(existing), deduplicated: true };
			}

			checkStoryExists(storyId);
			requestFingerprints.set(requestId, fp);

			const task: Task = {
				id: "mock-mem-cmp-" + bridge.nextSerial(),
				requestId,
				taskType: "memory_compress_v1",
				scopeKey: `${storyId}:${channel ?? "all"}:t${tier}`,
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
			bridge.registerRunner(requestId, t =>
				runCompressTask(t, { storyId, channel, tier, startSeq, endSeq }),
			);
			bridge.snapshot.tasks.unshift(task);
			bridge.changed(task);
			bridge.schedule();
			return { task: structuredClone(task), deduplicated: false };
		},

		memoryUpsertCharacterMemoryV1: async rawInput => {
			requireStoryReady();
			const storyId = requireText(rawInput.storyId, "storyId");
			checkStoryExists(storyId);
			const ownerId = requireText(rawInput.ownerId, "ownerId");
			const topicKey = requireText(rawInput.topicKey, "topicKey");
			const summary = requireText(rawInput.summary, "summary");
			const emotion = (rawInput.emotion ?? "").trim();
			const tension = (rawInput.tension ?? "").trim();
			const storyDate = (rawInput.storyDate ?? "").trim() || "2026-12-20";
			const originSeq = normOpt(rawInput.originSeq) ?? "0";
			parseNonNegativeSeq(originSeq, "originSeq");
			const isPrivate = Boolean(rawInput.isPrivate);

			const existing = characterMemories.find(
				m => m.storyId === storyId && m.ownerId === ownerId && m.topicKey === topicKey,
			);
			if (existing) {
				existing.summary = summary;
				existing.emotion = emotion;
				existing.tension = tension;
				existing.storyDate = storyDate;
				existing.originSeq = originSeq;
				existing.isPrivate = isPrivate;
				existing.status = "active";
				existing.userOverride = true;
				existing.createdRev = String(++revSerial);
				return structuredClone(existing);
			}

			const created: CharacterMemory = {
				id: `cm-${String(++memSerial).padStart(3, "0")}`,
				storyId,
				ownerId,
				topicKey,
				summary,
				emotion,
				tension,
				originSeq,
				createdRev: String(++revSerial),
				storyDate,
				isPrivate,
				status: "active",
				pinned: false,
				userOverride: true,
				suppressed: false,
			};
			characterMemories.push(created);
			return structuredClone(created);
		},

		memoryListCharacterMemoriesV1: async (storyId, viewerIds, groupSecretFilter, includeSuppressed) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const viewers = dedupeIds(viewerIds);
			if (viewers.length === 0) {
				throw { code: "VALIDATION_ERROR", message: "viewerIds must contain at least one ID", retryable: false } satisfies IpcErrorV1;
			}
			const effectiveGroupFilter = Boolean(groupSecretFilter) || viewers.length >= 2;

			return structuredClone(
				characterMemories
					.filter(m => m.storyId === sid)
					.filter(m => includeSuppressed || !m.suppressed)
					.filter(m => {
						if (effectiveGroupFilter) {
							if (m.isPrivate) return false;
							if (BigInt(m.originSeq) > 0n) {
								const ev = phase1.getEffectiveEvent(sid, m.originSeq);
								if (!ev) return false;
								return viewers.every(v => ev.audienceIds.includes(v));
							}
							return viewers.every(v => v === m.ownerId);
						}
						return viewers.includes(m.ownerId);
					}),
			);
		},

		memoryListSummariesV1: async (storyId, viewerIds, includeSuppressed) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const viewers = dedupeIds(viewerIds);
			if (viewers.length === 0) {
				throw { code: "VALIDATION_ERROR", message: "viewerIds must contain at least one ID", retryable: false } satisfies IpcErrorV1;
			}

			const visibleEpisodes = episodes
				.filter(ep => ep.storyId === sid)
				.filter(ep => includeSuppressed || !ep.suppressed)
				.filter(ep => viewers.every(v => ep.witnessIds.includes(v)))
				.map(stripEpisode);

			const visibleBlockRows = arcBlocks
				.filter(blk => blk.storyId === sid)
				.filter(blk => includeSuppressed || !blk.suppressed)
				.filter(blk => viewers.every(v => blk.witnessIds.includes(v)));

			const visibleArcIds = new Set(visibleBlockRows.map(blk => blk.arcId));
			const visibleArcs = arcs
				.filter(arc => arc.storyId === sid && visibleArcIds.has(arc.id))
				.filter(arc => includeSuppressed || !arc.suppressed)
				.map(stripArc);

			return {
				storyId: sid,
				episodes: visibleEpisodes,
				arcs: visibleArcs,
				arcBlocks: visibleBlockRows.map(stripArcBlock),
			};
		},

		memoryGetUsedForEventV1: async (storyId, eventSeq) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const seq = parseNonNegativeSeq(requireText(eventSeq, "eventSeq"), "eventSeq").toString();
			return structuredClone(usedByEvent.get(usedKey(sid, seq)) ?? []);
		},

		memoryGetWatermarkV1: async (storyId, channel) => {
			requireStoryReady();
			const sid = requireText(storyId, "storyId");
			const ch = requireText(channel, "channel");
			return structuredClone(getOrCreateWatermark(sid, ch));
		},

		memoryRecallPreviewV1: async rawInput => {
			requireStoryReady();
			const storyId = requireText(rawInput.storyId, "storyId");
			const story = checkStoryExists(storyId);
			const channel = requireText(rawInput.channel, "channel");
			const speakerIds = dedupeIds(rawInput.speakerIds);
			if (speakerIds.length === 0) {
				throw { code: "VALIDATION_ERROR", message: "speakerIds must contain at least one ID", retryable: false } satisfies IpcErrorV1;
			}
			const audienceIds = dedupeIds(rawInput.audienceIds);
			const effectiveViewers = dedupeIds([...speakerIds, ...audienceIds]);
			const nonPersonaViewers = effectiveViewers.filter(id => phase1.getPerson(id)?.kind !== "persona");
			const effectiveGroupFilter =
				Boolean(rawInput.groupSecretFilter) ||
				channel.startsWith("group:") ||
				speakerIds.length >= 2 ||
				nonPersonaViewers.length >= 2;

			const shortTermBudgetTokens = Math.max(0, Math.floor(rawInput.shortTermBudgetTokens ?? 1000));
			const recalledBudgetTokens = Math.max(0, Math.floor(rawInput.recalledBudgetTokens ?? 2000));
			const queryTokens = tokenizeQuery(rawInput.userMessageBody);

			const memSnapshot = await phase1.handlers.memoryListV1({
				storyId,
				viewerIds: effectiveGroupFilter ? effectiveViewers : speakerIds,
				groupSecretFilter: effectiveGroupFilter,
				includeInactive: false,
			});

			interface Candidate {
				memoryKind: string;
				memoryId: string;
				label: string;
				storyDate: string;
				bucket: "short_term" | "recalled";
				priority: number;
				score: number;
			}

			const candidates: Candidate[] = [];

			// Open promises ALWAYS rank highest (priority 0).
			for (const wf of memSnapshot.worldFacts) {
				const isOpenPromise = wf.kind === "promise" && wf.status === "ongoing";
				const label = `${wf.kind}: ${wf.title}`;
				candidates.push({
					memoryKind: "world_fact",
					memoryId: wf.id,
					label,
					storyDate: wf.storyDate || "2026-12-20",
					bucket: "recalled",
					priority: isOpenPromise ? 0 : 2,
					score: overlapScore(`${wf.title} ${wf.detail}`, queryTokens),
				});
			}

			// Viewer-scoped character memories (privacy-filtered in group mode).
			const visibleCharMemories = characterMemories.filter(m => {
				if (m.storyId !== storyId || m.suppressed || m.status !== "active") return false;
				if (effectiveGroupFilter) {
					if (m.isPrivate) return false;
					if (BigInt(m.originSeq) > 0n) {
						const ev = phase1.getEffectiveEvent(storyId, m.originSeq);
						if (!ev) return false;
						return effectiveViewers.every(v => ev.audienceIds.includes(v));
					}
					return effectiveViewers.every(v => v === m.ownerId);
				}
				return speakerIds.includes(m.ownerId);
			});

			for (const cm of visibleCharMemories) {
				const label = `${cm.topicKey}: ${cm.summary}`;
				candidates.push({
					memoryKind: "character_memory",
					memoryId: cm.id,
					label,
					storyDate: cm.storyDate,
					bucket: "recalled",
					priority: 1,
					score: overlapScore(`${cm.topicKey} ${cm.summary}`, queryTokens),
				});
			}

			// Short-term notes (bucket 1).
			for (const note of memSnapshot.shortTermNotes) {
				const label = `${note.kind}: ${note.body}`;
				candidates.push({
					memoryKind: "short_term_note",
					memoryId: note.id,
					label,
					storyDate: "2026-12-20",
					bucket: "short_term",
					priority: note.pinned ? 0 : 3,
					score: overlapScore(`${note.noteKey} ${note.body}`, queryTokens),
				});
			}

			candidates.sort((a, b) => a.priority - b.priority || b.score - a.score || a.memoryId.localeCompare(b.memoryId));

			let usedShortTerm = 0;
			let usedRecalled = 0;
			const lines: string[] = [];
			const usedMemories: UsedMemoryRef[] = [];

			for (const cand of candidates) {
				const line = `[${cand.storyDate}] ${cand.label}`;
				const cost = estimateTokens(line);
				if (cand.bucket === "short_term") {
					if (usedShortTerm + cost > shortTermBudgetTokens) continue;
					usedShortTerm += cost;
				} else {
					if (usedRecalled + cost > recalledBudgetTokens) continue;
					usedRecalled += cost;
				}
				lines.push(line);
				usedMemories.push({
					position: usedMemories.length,
					memoryKind: cand.memoryKind,
					memoryId: cand.memoryId,
					label: cand.label,
					storyDate: cand.storyDate,
				});
			}

			const formattedBlock = lines.join("\n");
			return {
				storyId,
				effectiveClockAtMs: story.clock.effectiveClockAtMs,
				shortTermBudgetTokens,
				recalledBudgetTokens,
				formattedBlock,
				estimatedTokens: usedShortTerm + usedRecalled,
				usedMemories,
			};
		},
	};
}
