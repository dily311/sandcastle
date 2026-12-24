import type {
	CharacterMemoryV1 as CharacterMemory,
	MemoryCompressOutcomePayloadV1 as MemoryCompressOutcomePayload,
	MemoryExtractOutcomePayloadV1 as MemoryExtractOutcomePayload,
	MemoryRecallPreviewInputV1_Deserialize as MemoryRecallPreviewInput,
	MemoryRecallPreviewV1 as MemoryRecallPreview,
	MemorySummariesV1 as MemorySummaries,
	MemoryWatermarkV1 as MemoryWatermark,
	StartMemoryCompressInputV1_Deserialize as StartMemoryCompressInput,
	StartMemoryExtractInputV1_Deserialize as StartMemoryExtractInput,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as TaskRecord,
	UpsertCharacterMemoryInputV1_Deserialize as UpsertCharacterMemoryInput,
	UsedMemoryRefV1 as UsedMemoryRef,
} from "$/lib/bindings";
import type { TaskTransport } from "$/lib/ipc/transport";
import { normalizeOptional } from "./phase1Store.svelte";

function parseError(error: unknown): { code: string | null; message: string } {
	if (error && typeof error === "object" && "message" in error) {
		const code = "code" in error && typeof error.code === "string" ? error.code : null;
		const msg = String(error.message);
		return { code, message: code ? `${code} · ${msg}` : msg };
	}
	return { code: null, message: String(error) };
}

function isTerminalStatus(status: TaskRecord["status"]): boolean {
	return status === "completed" || status === "failed" || status === "cancelled" || status === "interrupted";
}

export function parseMemoryExtractOutcome(resultText: string | null | undefined): MemoryExtractOutcomePayload | null {
	if (!resultText) return null;
	try {
		const parsed: unknown = JSON.parse(resultText);
		if (!parsed || typeof parsed !== "object") return null;
		const rec = parsed as Record<string, unknown>;
		if (
			typeof rec.storyId === "string" &&
			typeof rec.channel === "string" &&
			typeof rec.startSeq === "string" &&
			typeof rec.endSeq === "string" &&
			typeof rec.writtenShortTerm === "number" &&
			typeof rec.writtenWorldFacts === "number" &&
			typeof rec.writtenBeliefs === "number" &&
			typeof rec.writtenCharacterMemories === "number" &&
			typeof rec.writtenEpisode === "boolean" &&
			typeof rec.skippedUserOverrides === "number" &&
			typeof rec.skippedOlderWrites === "number" &&
			typeof rec.droppedInvalidOwner === "number" &&
			typeof rec.droppedItems === "number" &&
			typeof rec.settledMicrousd === "string"
		) {
			return {
				storyId: rec.storyId,
				channel: rec.channel,
				startSeq: rec.startSeq,
				endSeq: rec.endSeq,
				writtenShortTerm: rec.writtenShortTerm,
				writtenWorldFacts: rec.writtenWorldFacts,
				writtenBeliefs: rec.writtenBeliefs,
				writtenCharacterMemories: rec.writtenCharacterMemories,
				writtenEpisode: rec.writtenEpisode,
				skippedUserOverrides: rec.skippedUserOverrides,
				skippedOlderWrites: rec.skippedOlderWrites,
				droppedInvalidOwner: rec.droppedInvalidOwner,
				droppedItems: rec.droppedItems,
				settledMicrousd: rec.settledMicrousd,
			};
		}
		return null;
	} catch {
		return null;
	}
}

export function parseMemoryCompressOutcome(resultText: string | null | undefined): MemoryCompressOutcomePayload | null {
	if (!resultText) return null;
	try {
		const parsed: unknown = JSON.parse(resultText);
		if (!parsed || typeof parsed !== "object") return null;
		const rec = parsed as Record<string, unknown>;
		if (
			typeof rec.storyId === "string" &&
			typeof rec.tier === "number" &&
			typeof rec.startSeq === "string" &&
			typeof rec.endSeq === "string" &&
			typeof rec.createdBlocks === "number" &&
			typeof rec.reusedBlocks === "number" &&
			typeof rec.settledMicrousd === "string"
		) {
			return {
				storyId: rec.storyId,
				tier: rec.tier,
				startSeq: rec.startSeq,
				endSeq: rec.endSeq,
				createdBlocks: rec.createdBlocks,
				reusedBlocks: rec.reusedBlocks,
				settledMicrousd: rec.settledMicrousd,
			};
		}
		return null;
	} catch {
		return null;
	}
}

export function createPhase4Store({ commands, events }: TaskTransport) {
	// Watermark & stale count
	let watermark = $state.raw<MemoryWatermark | null>(null);
	let watermarkBusy = $state(false);
	let watermarkError = $state("");

	// Character memories / diary
	let characterMemories = $state.raw<CharacterMemory[]>([]);
	let charMemBusy = $state(false);
	let charMemNotice = $state("");
	let charMemError = $state("");

	// Summaries (episodes, neutral arcs, witness-scoped arcBlocks)
	let summaries = $state.raw<MemorySummaries | null>(null);
	let summariesBusy = $state(false);
	let summariesError = $state("");

	// Used memories audit lookup
	let usedMemories = $state.raw<UsedMemoryRef[]>([]);
	let usedMemoriesSeq = $state("");
	let usedMemoriesBusy = $state(false);
	let usedMemoriesError = $state("");

	// Recall preview
	let recallPreview = $state.raw<MemoryRecallPreview | null>(null);
	let recallPreviewBusy = $state(false);
	let recallPreviewError = $state("");

	// Background extract job
	let extractTask = $state.raw<TaskRecord | null>(null);
	let extractOutcome = $state.raw<MemoryExtractOutcomePayload | null>(null);
	let extractBusy = $state(false);
	let extractNotice = $state("");
	let extractError = $state("");

	// Background compress job
	let compressTask = $state.raw<TaskRecord | null>(null);
	let compressOutcome = $state.raw<MemoryCompressOutcomePayload | null>(null);
	let compressBusy = $state(false);
	let compressNotice = $state("");
	let compressError = $state("");

	let storyUnavailable = $state(false);

	let unlisten: (() => void) | undefined;
	let subscribing: Promise<void> | null = null;
	let disposed = false;
	const waiters = new Map<string, Set<(task: TaskRecord) => void>>();

	function recordError(error: unknown): string {
		const parsed = parseError(error);
		if (parsed.code === "STORY_STORE_UNAVAILABLE") storyUnavailable = true;
		return parsed.message;
	}

	function notifyWaiters(task: TaskRecord) {
		const set = waiters.get(task.id);
		if (!set) return;
		for (const resolve of set) resolve(task);
		waiters.delete(task.id);
	}

	function applyExtractTask(task: TaskRecord) {
		extractTask = task;
		if (task.status === "completed") {
			const parsed = parseMemoryExtractOutcome(task.resultText);
			if (parsed) {
				extractOutcome = parsed;
				extractNotice = `Extract complete #${parsed.startSeq}-${parsed.endSeq} · notes=${parsed.writtenShortTerm} facts=${parsed.writtenWorldFacts} beliefs=${parsed.writtenBeliefs} diary=${parsed.writtenCharacterMemories} ep=${String(parsed.writtenEpisode)} · ${parsed.settledMicrousd} µUSD`;
			} else {
				extractNotice = `Extract task ${task.id} completed`;
			}
			void getWatermark(extractOutcome?.storyId ?? task.scopeKey.split(":")[0] ?? "story-root", extractOutcome?.channel ?? task.scopeKey.split(":")[1] ?? "scene");
		} else if (task.status === "failed" && task.error) {
			extractError = `${task.error.code} · ${task.error.message}`;
		} else if (task.status === "cancelled") {
			extractNotice = `Cancelled extract task ${task.id}`;
		}
		if (isTerminalStatus(task.status)) notifyWaiters(task);
	}

	function applyCompressTask(task: TaskRecord) {
		compressTask = task;
		if (task.status === "completed") {
			const parsed = parseMemoryCompressOutcome(task.resultText);
			if (parsed) {
				compressOutcome = parsed;
				compressNotice = `Compress T${parsed.tier} #${parsed.startSeq}-${parsed.endSeq} · created=${parsed.createdBlocks} reused=${parsed.reusedBlocks} · ${parsed.settledMicrousd} µUSD`;
			} else {
				compressNotice = `Compress task ${task.id} completed`;
			}
			const scopeParts = task.scopeKey.split(":");
			const sid = compressOutcome?.storyId ?? scopeParts[0] ?? "story-root";
			const ch = scopeParts[1] && scopeParts[1] !== "all" ? scopeParts[1] : "scene";
			void getWatermark(sid, ch);
		} else if (task.status === "failed" && task.error) {
			compressError = `${task.error.code} · ${task.error.message}`;
		} else if (task.status === "cancelled") {
			compressNotice = `Cancelled compress task ${task.id}`;
		}
		if (isTerminalStatus(task.status)) notifyWaiters(task);
	}

	async function syncTrackedTasks(taskId: string) {
		if (disposed) return;
		const isExt = extractTask?.id === taskId;
		const isCmp = compressTask?.id === taskId;
		if (!isExt && !isCmp) return;
		try {
			const snapshot = await commands.taskSnapshotV1();
			const updated = snapshot.tasks.find(t => t.id === taskId);
			if (!updated) return;
			if (isExt) applyExtractTask(updated);
			if (isCmp) applyCompressTask(updated);
		} catch (error) {
			const msg = recordError(error);
			if (isExt) extractError = msg;
			if (isCmp) compressError = msg;
		}
	}

	function onTaskEvent(event: TaskEvent) {
		if (disposed || event.kind !== "lifecycleChanged") return;
		if (event.taskId === extractTask?.id || event.taskId === compressTask?.id) {
			void syncTrackedTasks(event.taskId);
		}
	}

	function ensureSubscribed(): Promise<void> {
		if (unlisten || disposed) return Promise.resolve();
		if (subscribing) return subscribing;
		subscribing = events.taskEvent
			.listen(({ payload }) => onTaskEvent(payload))
			.then(fn => {
				if (disposed) fn();
				else unlisten = fn;
			})
			.catch(error => {
				extractError = `Event subscription failed · ${recordError(error)}`;
			})
			.finally(() => {
				subscribing = null;
			});
		return subscribing;
	}

	function start() {
		return ensureSubscribed();
	}

	function destroy() {
		disposed = true;
		unlisten?.();
		unlisten = undefined;
		waiters.clear();
	}

	function waitForTaskCompletion(taskId: string, timeoutMs = 4000): Promise<TaskRecord | null> {
		const current =
			extractTask?.id === taskId
				? extractTask
				: compressTask?.id === taskId
					? compressTask
					: null;
		if (current && isTerminalStatus(current.status)) {
			return Promise.resolve(current);
		}
		return new Promise(resolve => {
			const timer = setTimeout(() => {
				const set = waiters.get(taskId);
				if (set) {
					set.delete(onDone);
					if (set.size === 0) waiters.delete(taskId);
				}
				const latest =
					extractTask?.id === taskId
						? extractTask
						: compressTask?.id === taskId
							? compressTask
							: null;
				resolve(latest);
			}, timeoutMs);
			const onDone = (done: TaskRecord) => {
				clearTimeout(timer);
				resolve(done);
			};
			const existingSet = waiters.get(taskId);
			if (existingSet) existingSet.add(onDone);
			else waiters.set(taskId, new Set([onDone]));
		});
	}

	async function startExtract(input: StartMemoryExtractInput): Promise<TaskRecord | null> {
		await ensureSubscribed();
		extractBusy = true;
		extractError = "";
		extractNotice = "";
		extractOutcome = null;
		try {
			const res = await commands.memoryExtractStartV1({
				requestId: input.requestId.trim(),
				storyId: input.storyId.trim(),
				channel: input.channel.trim(),
				profileId: input.profileId.trim(),
				modelOverride: normalizeOptional(input.modelOverride),
				startSeq: normalizeOptional(input.startSeq),
				endSeq: normalizeOptional(input.endSeq),
				includeEpisode: input.includeEpisode,
			});
			storyUnavailable = false;
			applyExtractTask(res.task);
			if (res.deduplicated) {
				extractNotice = `Deduplicated extract request ${res.task.requestId}`;
			} else if (!isTerminalStatus(res.task.status)) {
				extractNotice = `Started extract task ${res.task.id}`;
			}
			return res.task;
		} catch (error) {
			extractError = recordError(error);
			return null;
		} finally {
			extractBusy = false;
		}
	}

	async function startCompress(input: StartMemoryCompressInput): Promise<TaskRecord | null> {
		await ensureSubscribed();
		compressBusy = true;
		compressError = "";
		compressNotice = "";
		compressOutcome = null;
		try {
			const res = await commands.memoryCompressStartV1({
				requestId: input.requestId.trim(),
				storyId: input.storyId.trim(),
				channel: normalizeOptional(input.channel),
				tier: input.tier,
				startSeq: input.startSeq.trim(),
				endSeq: input.endSeq.trim(),
				profileId: input.profileId.trim(),
				modelOverride: normalizeOptional(input.modelOverride),
				titleHint: normalizeOptional(input.titleHint),
			});
			storyUnavailable = false;
			applyCompressTask(res.task);
			if (res.deduplicated) {
				compressNotice = `Deduplicated compress request ${res.task.requestId}`;
			} else if (!isTerminalStatus(res.task.status)) {
				compressNotice = `Started compress task ${res.task.id}`;
			}
			return res.task;
		} catch (error) {
			compressError = recordError(error);
			return null;
		} finally {
			compressBusy = false;
		}
	}

	async function upsertCharacterMemory(input: UpsertCharacterMemoryInput): Promise<CharacterMemory | null> {
		charMemBusy = true;
		charMemError = "";
		charMemNotice = "";
		try {
			const saved = await commands.memoryUpsertCharacterMemoryV1({
				storyId: input.storyId.trim(),
				ownerId: input.ownerId.trim(),
				topicKey: input.topicKey.trim(),
				summary: input.summary.trim(),
				emotion: input.emotion.trim(),
				tension: input.tension.trim(),
				storyDate: input.storyDate.trim(),
				originSeq: normalizeOptional(input.originSeq),
				isPrivate: input.isPrivate,
			});
			storyUnavailable = false;
			charMemNotice = `Saved diary memory ${saved.id} (${saved.ownerId}:${saved.topicKey}, private=${String(saved.isPrivate)})`;
			return saved;
		} catch (error) {
			charMemError = recordError(error);
			return null;
		} finally {
			charMemBusy = false;
		}
	}

	async function listCharacterMemories(
		storyId: string,
		viewerIds: string[],
		groupSecretFilter: boolean,
		includeSuppressed = false,
	): Promise<CharacterMemory[]> {
		charMemBusy = true;
		charMemError = "";
		try {
			const rows = await commands.memoryListCharacterMemoriesV1(
				storyId.trim(),
				viewerIds.map(v => v.trim()).filter(Boolean),
				groupSecretFilter,
				includeSuppressed,
			);
			storyUnavailable = false;
			characterMemories = rows;
			return rows;
		} catch (error) {
			charMemError = recordError(error);
			return [];
		} finally {
			charMemBusy = false;
		}
	}

	async function listSummaries(
		storyId: string,
		viewerIds: string[],
		includeSuppressed = false,
	): Promise<MemorySummaries | null> {
		summariesBusy = true;
		summariesError = "";
		try {
			const res = await commands.memoryListSummariesV1(
				storyId.trim(),
				viewerIds.map(v => v.trim()).filter(Boolean),
				includeSuppressed,
			);
			storyUnavailable = false;
			summaries = res;
			return res;
		} catch (error) {
			summariesError = recordError(error);
			return null;
		} finally {
			summariesBusy = false;
		}
	}

	async function getUsedForEvent(storyId: string, eventSeq: string): Promise<UsedMemoryRef[]> {
		usedMemoriesBusy = true;
		usedMemoriesError = "";
		usedMemoriesSeq = eventSeq.trim();
		try {
			const refs = await commands.memoryGetUsedForEventV1(storyId.trim(), eventSeq.trim());
			storyUnavailable = false;
			usedMemories = refs;
			return refs;
		} catch (error) {
			usedMemoriesError = recordError(error);
			return [];
		} finally {
			usedMemoriesBusy = false;
		}
	}

	async function getWatermark(storyId: string, channel: string): Promise<MemoryWatermark | null> {
		watermarkBusy = true;
		watermarkError = "";
		try {
			const wm = await commands.memoryGetWatermarkV1(storyId.trim(), channel.trim());
			storyUnavailable = false;
			watermark = wm;
			return wm;
		} catch (error) {
			watermarkError = recordError(error);
			return null;
		} finally {
			watermarkBusy = false;
		}
	}

	async function previewRecall(input: MemoryRecallPreviewInput): Promise<MemoryRecallPreview | null> {
		recallPreviewBusy = true;
		recallPreviewError = "";
		try {
			const res = await commands.memoryRecallPreviewV1({
				storyId: input.storyId.trim(),
				channel: input.channel.trim(),
				speakerIds: input.speakerIds.map(s => s.trim()).filter(Boolean),
				audienceIds: input.audienceIds.map(s => s.trim()).filter(Boolean),
				groupSecretFilter: input.groupSecretFilter,
				requestId: normalizeOptional(input.requestId),
				userMessageBody: normalizeOptional(input.userMessageBody),
				shortTermBudgetTokens: input.shortTermBudgetTokens ?? null,
				recalledBudgetTokens: input.recalledBudgetTokens ?? null,
				profileId: normalizeOptional(input.profileId),
			});
			storyUnavailable = false;
			recallPreview = res;
			return res;
		} catch (error) {
			recallPreviewError = recordError(error);
			return null;
		} finally {
			recallPreviewBusy = false;
		}
	}

	return {
		get storyUnavailable() { return storyUnavailable; },

		get watermark() { return watermark; },
		get watermarkBusy() { return watermarkBusy; },
		get watermarkError() { return watermarkError; },

		get characterMemories() { return characterMemories; },
		get charMemBusy() { return charMemBusy; },
		get charMemNotice() { return charMemNotice; },
		get charMemError() { return charMemError; },

		get summaries() { return summaries; },
		get summariesBusy() { return summariesBusy; },
		get summariesError() { return summariesError; },

		get usedMemories() { return usedMemories; },
		get usedMemoriesSeq() { return usedMemoriesSeq; },
		get usedMemoriesBusy() { return usedMemoriesBusy; },
		get usedMemoriesError() { return usedMemoriesError; },

		get recallPreview() { return recallPreview; },
		get recallPreviewBusy() { return recallPreviewBusy; },
		get recallPreviewError() { return recallPreviewError; },

		get extractTask() { return extractTask; },
		get extractOutcome() { return extractOutcome; },
		get extractBusy() { return extractBusy; },
		get extractNotice() { return extractNotice; },
		get extractError() { return extractError; },

		get compressTask() { return compressTask; },
		get compressOutcome() { return compressOutcome; },
		get compressBusy() { return compressBusy; },
		get compressNotice() { return compressNotice; },
		get compressError() { return compressError; },

		start,
		destroy,
		waitForTaskCompletion,
		startExtract,
		startCompress,
		upsertCharacterMemory,
		listCharacterMemories,
		listSummaries,
		getUsedForEvent,
		getWatermark,
		previewRecall,
	};
}

export type Phase4Store = ReturnType<typeof createPhase4Store>;
