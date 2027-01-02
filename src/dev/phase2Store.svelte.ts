import type {
	CacheDiagnosticV1_Serialize as CacheDiagnostic,
	GenerateOutcomePayloadV1 as GenerateOutcomePayload,
	HeldDraftActionV1 as HeldDraftAction,
	HeldDraftV1_Serialize as HeldDraft,
	ResolveHeldDraftResultV1_Serialize as ResolveHeldDraftResult,
	StartGenerateInputV1_Deserialize as StartGenerateInput,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as TaskRecord,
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

export function parseGenerateOutcome(resultText: string | null | undefined): GenerateOutcomePayload | null {
	if (!resultText) return null;
	try {
		const parsed: unknown = JSON.parse(resultText);
		if (!parsed || typeof parsed !== "object" || !("outcome" in parsed)) return null;
		const rec = parsed as Record<string, unknown>;
		if (
			rec.outcome === "committed" &&
			typeof rec.eventUid === "string" &&
			typeof rec.eventSeq === "string" &&
			typeof rec.settledMicrousd === "string" &&
			typeof rec.prefixHash === "string"
		) {
			return {
				outcome: "committed",
				eventUid: rec.eventUid,
				eventSeq: rec.eventSeq,
				settledMicrousd: rec.settledMicrousd,
				prefixHash: rec.prefixHash,
			};
		}
		if (
			rec.outcome === "heldDraft" &&
			typeof rec.draftId === "string" &&
			typeof rec.conflictReason === "string" &&
			typeof rec.settledMicrousd === "string" &&
			typeof rec.prefixHash === "string"
		) {
			return {
				outcome: "heldDraft",
				draftId: rec.draftId,
				conflictReason: rec.conflictReason,
				settledMicrousd: rec.settledMicrousd,
				prefixHash: rec.prefixHash,
			};
		}
		return null;
	} catch {
		return null;
	}
}

export function createPhase2Store({ commands, events }: TaskTransport) {
	let activeTask = $state.raw<TaskRecord | null>(null);
	let activeStoryId = $state("");
	let streamingText = $state("");
	let streamingSeq = $state("0");
	let lastOutcome = $state.raw<GenerateOutcomePayload | null>(null);
	let lastDeduplicated = $state(false);
	let generating = $state(false);
	let generateBusy = $state(false);
	let generateNotice = $state("");
	let generateError = $state("");

	let heldDrafts = $state.raw<HeldDraft[]>([]);
	let includeResolvedDrafts = $state(false);
	let lastResolveResult = $state.raw<ResolveHeldDraftResult | null>(null);
	let draftsBusy = $state(false);
	let draftsError = $state("");

	let cacheDiagnostics = $state.raw<CacheDiagnostic[]>([]);
	let diagBusy = $state(false);
	let diagError = $state("");

	let models = $state.raw<string[]>([]);
	let modelsProfileId = $state("");
	let modelsBusy = $state(false);
	let modelsError = $state("");

	let storyUnavailable = $state(false);

	let unlisten: (() => void) | undefined;
	let subscribing: Promise<void> | null = null;
	let disposed = false;
	let completionWaiters = new Set<(task: TaskRecord) => void>();
	let lastSyncedTaskId = "";

	function recordError(error: unknown): string {
		const parsed = parseError(error);
		if (parsed.code === "STORY_STORE_UNAVAILABLE") storyUnavailable = true;
		return parsed.message;
	}

	function applyTaskRecord(task: TaskRecord, notifyWaiters = true) {
		activeTask = task;
		const terminal = task.status === "completed" || task.status === "failed" || task.status === "cancelled" || task.status === "interrupted";
		generating = task.status === "pending" || task.status === "running";
		if (task.status === "completed") {
			const parsed = parseGenerateOutcome(task.resultText);
			if (parsed) lastOutcome = parsed;
			const lastAttempt = task.attempts[task.attempts.length - 1];
			if (!streamingText && lastAttempt?.checkpointText) {
				streamingText = lastAttempt.checkpointText;
			}
			generateNotice = parsed
				? parsed.outcome === "committed"
					? `Committed event #${parsed.eventSeq} (${parsed.eventUid})`
					: `Held draft ${parsed.draftId} (${parsed.conflictReason})`
				: `Generation task ${task.id} completed`;
		} else if (task.status === "failed" && task.error) {
			generateError = `${task.error.code} · ${task.error.message}`;
		} else if (task.status === "cancelled") {
			generateNotice = `Cancelled generation task ${task.id}`;
		}

		if (terminal && notifyWaiters) {
			for (const resolve of completionWaiters) resolve(task);
			completionWaiters.clear();
			if (activeStoryId && lastSyncedTaskId !== `${task.id}:${task.version}`) {
				lastSyncedTaskId = `${task.id}:${task.version}`;
				void refreshHeldDrafts(activeStoryId);
				void refreshCacheDiagnostics(activeStoryId);
			}
		}
	}

	async function syncActiveTask() {
		if (!activeTask || disposed) return;
		const targetId = activeTask.id;
		try {
			const snapshot = await commands.taskSnapshotV1();
			const updated = snapshot.tasks.find(t => t.id === targetId);
			if (updated) {
				const activeProgress = snapshot.activeProgress.find(p => p.taskId === targetId);
				if (activeProgress && BigInt(activeProgress.progressSeq) > BigInt(streamingSeq)) {
					streamingSeq = activeProgress.progressSeq;
					streamingText = activeProgress.cumulativeText;
				}
				applyTaskRecord(updated);
			}
		} catch (error) {
			generateError = recordError(error);
		}
	}

	function onTaskEvent(event: TaskEvent) {
		if (disposed || !activeTask) return;
		if (event.kind === "progressUpdated") {
			if (event.progress.taskId !== activeTask.id) return;
			if (BigInt(event.progress.progressSeq) <= BigInt(streamingSeq)) return;
			streamingSeq = event.progress.progressSeq;
			streamingText = event.progress.cumulativeText;
			return;
		}
		if (event.taskId === activeTask.id) {
			void syncActiveTask();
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
				generateError = `Event subscription failed · ${recordError(error)}`;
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
		completionWaiters.clear();
	}

	async function startGeneration(input: StartGenerateInput): Promise<TaskRecord | null> {
		await ensureSubscribed();
		generateBusy = true;
		generateError = "";
		generateNotice = "";
		const requestId = input.requestId.trim();
		const storyId = input.storyId.trim();
		const channel = input.channel.trim();
		const profileId = input.profileId.trim();
		const speakerIds = input.speakerIds.map(s => s.trim()).filter(Boolean);
		const audienceIds = input.audienceIds.map(s => s.trim()).filter(Boolean);

		try {
			const res = await commands.generateStartV1({
				requestId,
				storyId,
				channel,
				profileId,
				modelOverride: normalizeOptional(input.modelOverride),
				speakerIds,
				audienceIds,
				userMessageBody: normalizeOptional(input.userMessageBody),
				userActorId: normalizeOptional(input.userActorId),
				groupSecretFilter: input.groupSecretFilter,
				temperatureMilli: input.temperatureMilli ?? null,
				thinkingLevel: normalizeOptional(input.thinkingLevel),
			});
			storyUnavailable = false;
			activeStoryId = storyId;
			lastDeduplicated = res.deduplicated;
			if (!res.deduplicated || activeTask?.id !== res.task.id) {
				streamingText = "";
				streamingSeq = "0";
				lastOutcome = null;
			}
			applyTaskRecord(res.task);
			if (res.deduplicated) {
				generateNotice = `Deduplicated generation request ${res.task.requestId}`;
			} else if (res.task.status === "pending" || res.task.status === "running") {
				generateNotice = `Started generation task ${res.task.id}`;
			}
			return res.task;
		} catch (error) {
			generateError = recordError(error);
			return null;
		} finally {
			generateBusy = false;
		}
	}

	function waitForCompletion(timeoutMs = 5000): Promise<TaskRecord | null> {
		const task = activeTask;
		if (!task) return Promise.resolve(null);
		if (task.status === "completed" || task.status === "failed" || task.status === "cancelled" || task.status === "interrupted") {
			return Promise.resolve(task);
		}
		return new Promise(resolve => {
			const timer = setTimeout(() => {
				completionWaiters.delete(onDone);
				resolve(activeTask);
			}, timeoutMs);
			const onDone = (done: TaskRecord) => {
				clearTimeout(timer);
				resolve(done);
			};
			completionWaiters.add(onDone);
		});
	}

	async function cancelActiveGeneration() {
		if (!activeTask) return null;
		generateError = "";
		try {
			const outcome = await commands.taskCancelV1(activeTask.id, activeTask.version);
			if (outcome.outcome === "cancelled" || outcome.outcome === "alreadyTerminal" || outcome.outcome === "alreadyInterrupted") {
				applyTaskRecord(outcome.task);
			} else if (outcome.outcome === "versionConflict") {
				generateNotice = `Version conflict · ${activeTask.id} is ${outcome.currentStatus} at v${outcome.currentVersion}`;
				await syncActiveTask();
			} else {
				generateNotice = `Task ${activeTask.id} not found`;
			}
			return outcome;
		} catch (error) {
			generateError = recordError(error);
			return null;
		}
	}

	async function refreshHeldDrafts(storyId: string = activeStoryId) {
		const id = normalizeOptional(storyId);
		if (!id) {
			heldDrafts = [];
			return [];
		}
		draftsBusy = true;
		draftsError = "";
		try {
			const list = await commands.generateListHeldDraftsV1(id, includeResolvedDrafts);
			storyUnavailable = false;
			heldDrafts = list;
			activeStoryId = id;
			return list;
		} catch (error) {
			draftsError = recordError(error);
			return [];
		} finally {
			draftsBusy = false;
		}
	}

	async function resolveHeldDraft(draftId: string, action: HeldDraftAction): Promise<ResolveHeldDraftResult | null> {
		draftsBusy = true;
		draftsError = "";
		try {
			const result = await commands.generateResolveHeldDraftV1(draftId.trim(), action, null, null);
			storyUnavailable = false;
			lastResolveResult = result;
			generateNotice = action === "commit_anyway"
				? `Committed held draft ${result.draft.id} as event #${result.committedEvent?.seq ?? "?"}`
				: `Discarded held draft ${result.draft.id}`;
			if (activeStoryId) {
				await refreshHeldDrafts(activeStoryId);
			}
			return result;
		} catch (error) {
			draftsError = recordError(error);
			return null;
		} finally {
			draftsBusy = false;
		}
	}

	async function refreshCacheDiagnostics(storyId: string = activeStoryId, limit = 50) {
		const id = normalizeOptional(storyId);
		if (!id) {
			cacheDiagnostics = [];
			return [];
		}
		diagBusy = true;
		diagError = "";
		try {
			const list = await commands.generateListCacheDiagnosticsV1(id, limit);
			storyUnavailable = false;
			cacheDiagnostics = list;
			activeStoryId = id;
			return list;
		} catch (error) {
			diagError = recordError(error);
			return [];
		} finally {
			diagBusy = false;
		}
	}

	async function listModels(profileId: string): Promise<string[] | null> {
		const id = profileId.trim();
		if (!id) {
			models = [];
			modelsError = "VALIDATION_ERROR · profileId must not be empty";
			return null;
		}
		modelsBusy = true;
		modelsError = "";
		modelsProfileId = id;
		try {
			const list = await commands.providerListModelsV1(id);
			storyUnavailable = false;
			models = list;
			return list;
		} catch (error) {
			models = [];
			modelsError = recordError(error);
			return null;
		} finally {
			modelsBusy = false;
		}
	}

	return {
		get storyUnavailable() { return storyUnavailable; },

		get activeTask() { return activeTask; },
		get activeStoryId() { return activeStoryId; },
		set activeStoryId(v: string) { activeStoryId = v; },
		get streamingText() { return streamingText; },
		get streamingSeq() { return streamingSeq; },
		get lastOutcome() { return lastOutcome; },
		get lastDeduplicated() { return lastDeduplicated; },
		get generating() { return generating; },
		get generateBusy() { return generateBusy; },
		get generateNotice() { return generateNotice; },
		get generateError() { return generateError; },

		get heldDrafts() { return heldDrafts; },
		get includeResolvedDrafts() { return includeResolvedDrafts; },
		set includeResolvedDrafts(v: boolean) { includeResolvedDrafts = v; },
		get lastResolveResult() { return lastResolveResult; },
		get draftsBusy() { return draftsBusy; },
		get draftsError() { return draftsError; },

		get cacheDiagnostics() { return cacheDiagnostics; },
		get diagBusy() { return diagBusy; },
		get diagError() { return diagError; },

		get models() { return models; },
		get modelsProfileId() { return modelsProfileId; },
		get modelsBusy() { return modelsBusy; },
		get modelsError() { return modelsError; },

		start,
		destroy,
		syncActiveTask,
		startGeneration,
		waitForCompletion,
		cancelActiveGeneration,
		refreshHeldDrafts,
		resolveHeldDraft,
		refreshCacheDiagnostics,
		listModels,
	};
}

export type Phase2Store = ReturnType<typeof createPhase2Store>;
