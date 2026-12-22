import type {
	CharacterRoutineV1 as CharacterRoutine,
	EvaluateProactiveInputV1_Deserialize as EvaluateProactiveInput,
	ProactiveDeliverOutcomePayloadV1_Serialize as ProactiveDeliverOutcomePayload,
	ProactiveEvalResultV1_Serialize as ProactiveEvalResult,
	ProactivePolicyV1 as ProactivePolicy,
	ReadAnnotationV1_Serialize as ReadAnnotation,
	ReadProgressV1 as ReadProgress,
	ReadViewSnapshotV1_Serialize as ReadViewSnapshot,
	SceneHandoffInputV1_Deserialize as SceneHandoffInput,
	SceneHandoffResultV1_Serialize as SceneHandoffResult,
	ScheduledEventStatusV1,
	ScheduledEventV1_Serialize as ScheduledEvent,
	SetProactivePolicyInputV1 as SetProactivePolicyInput,
	SetReadProgressInputV1 as SetReadProgressInput,
	SetStoryEraInputV1_Deserialize as SetStoryEraInput,
	StoryEraSettingsV1 as StoryEraSettings,
	StoryThreadV1 as StoryThread,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as TaskRecord,
	UpsertReadAnnotationInputV1_Deserialize as UpsertReadAnnotationInput,
	UpsertRoutineInputV1_Deserialize as UpsertRoutineInput,
	UpsertThreadInputV1_Deserialize as UpsertThreadInput,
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

function isScheduledStatus(value: unknown): value is ScheduledEventStatusV1 {
	return (
		value === "pending" ||
		value === "dispatched" ||
		value === "delivered" ||
		value === "cancelled" ||
		value === "failed" ||
		value === "skipped"
	);
}

export function parseProactiveDeliverOutcome(
	resultText: string | null | undefined,
): ProactiveDeliverOutcomePayload | null {
	if (!resultText) return null;
	try {
		const parsed: unknown = JSON.parse(resultText);
		if (!parsed || typeof parsed !== "object") return null;
		const rec = parsed as Record<string, unknown>;
		if (
			typeof rec.scheduledEventId === "string" &&
			typeof rec.storyId === "string" &&
			typeof rec.channel === "string" &&
			isScheduledStatus(rec.status) &&
			typeof rec.settledMicrousd === "string"
		) {
			return {
				scheduledEventId: rec.scheduledEventId,
				storyId: rec.storyId,
				channel: rec.channel,
				status: rec.status,
				deliveredEventSeq: typeof rec.deliveredEventSeq === "string" ? rec.deliveredEventSeq : null,
				skipReason: typeof rec.skipReason === "string" ? rec.skipReason : null,
				settledMicrousd: rec.settledMicrousd,
			};
		}
		return null;
	} catch {
		return null;
	}
}

export function createPhase5Store({ commands, events }: TaskTransport) {
	// Active story/viewer context
	let activeStoryId = $state("story-root");
	let activeViewerId = $state("person-me");

	// Era skin
	let eraSettings = $state.raw<StoryEraSettings | null>(null);
	let eraBusy = $state(false);
	let eraNotice = $state("");
	let eraError = $state("");

	// Threads (viewer-scoped)
	let threads = $state.raw<StoryThread[]>([]);
	let threadsBusy = $state(false);
	let threadsNotice = $state("");
	let threadsError = $state("");

	// S2 Handoff preview / confirm
	let handoffResult = $state.raw<SceneHandoffResult | null>(null);
	let handoffBusy = $state(false);
	let handoffNotice = $state("");
	let handoffError = $state("");

	// S9 ReadView, annotations & progress
	let readView = $state.raw<ReadViewSnapshot | null>(null);
	let readViewBusy = $state(false);
	let readViewNotice = $state("");
	let readViewError = $state("");

	// S4 Routines
	let routines = $state.raw<CharacterRoutine[]>([]);
	let routineBusy = $state(false);
	let routineNotice = $state("");
	let routineError = $state("");

	// S12 Proactive policy & scheduler
	let policy = $state.raw<ProactivePolicy | null>(null);
	let scheduledEvents = $state.raw<ScheduledEvent[]>([]);
	let lastEvalResult = $state.raw<ProactiveEvalResult | null>(null);
	let lastDeliverOutcome = $state.raw<ProactiveDeliverOutcomePayload | null>(null);
	let includeTerminalEvents = $state(true);
	let scheduleBusy = $state(false);
	let scheduleNotice = $state("");
	let scheduleError = $state("");

	let storyUnavailable = $state(false);

	let unlisten: (() => void) | undefined;
	let subscribing: Promise<void> | null = null;
	let disposed = false;
	const trackedTaskIds = new Set<string>();
	const taskCache = new Map<string, TaskRecord>();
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

	function applyProactiveTask(task: TaskRecord) {
		taskCache.set(task.id, task);
		if (task.status === "completed") {
			const outcome = parseProactiveDeliverOutcome(task.resultText);
			if (outcome) {
				lastDeliverOutcome = outcome;
				scheduleNotice =
					outcome.status === "delivered"
						? `Delivered ${outcome.scheduledEventId} -> event #${outcome.deliveredEventSeq ?? "?"} · ${outcome.settledMicrousd} µUSD`
						: `Skipped ${outcome.scheduledEventId} (${outcome.skipReason ?? "gated"}) · ${outcome.settledMicrousd} µUSD`;
			}
			void listEvents(activeStoryId, includeTerminalEvents);
		} else if (task.status === "failed" && task.error) {
			scheduleError = `${task.error.code} · ${task.error.message}`;
		}
		if (isTerminalStatus(task.status)) notifyWaiters(task);
	}

	async function syncTrackedTask(taskId: string) {
		if (disposed || !trackedTaskIds.has(taskId)) return;
		try {
			const snapshot = await commands.taskSnapshotV1();
			const updated = snapshot.tasks.find(t => t.id === taskId);
			if (!updated) return;
			applyProactiveTask(updated);
		} catch (error) {
			scheduleError = recordError(error);
		}
	}

	function onTaskEvent(event: TaskEvent) {
		if (disposed || event.kind !== "lifecycleChanged") return;
		if (trackedTaskIds.has(event.taskId)) {
			void syncTrackedTask(event.taskId);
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
				scheduleError = `Event subscription failed · ${recordError(error)}`;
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
		trackedTaskIds.clear();
		taskCache.clear();
	}

	function waitForTaskCompletion(taskId: string, timeoutMs = 4000): Promise<TaskRecord | null> {
		const current = taskCache.get(taskId);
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
				resolve(taskCache.get(taskId) ?? null);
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

	async function setEra(input: SetStoryEraInput): Promise<StoryEraSettings | null> {
		eraBusy = true;
		eraError = "";
		eraNotice = "";
		try {
			const saved = await commands.surfaceSetEraV1({
				storyId: input.storyId.trim(),
				eraSkin: input.eraSkin,
				customLabelsJson: normalizeOptional(input.customLabelsJson),
			});
			storyUnavailable = false;
			eraSettings = saved;
			eraNotice = `Era skin set to ${saved.eraSkin} on ${saved.storyId}`;
			return saved;
		} catch (error) {
			eraError = recordError(error);
			return null;
		} finally {
			eraBusy = false;
		}
	}

	async function upsertThread(input: UpsertThreadInput): Promise<StoryThread | null> {
		threadsBusy = true;
		threadsError = "";
		threadsNotice = "";
		try {
			const saved = await commands.surfaceUpsertThreadV1({
				id: normalizeOptional(input.id),
				storyId: input.storyId.trim(),
				channel: input.channel.trim(),
				surfaceKind: input.surfaceKind,
				title: input.title.trim(),
				participantIds: input.participantIds.map(id => id.trim()).filter(Boolean),
				muted: Boolean(input.muted),
			});
			storyUnavailable = false;
			threadsNotice = `Saved thread ${saved.id} (${saved.channel})`;
			return saved;
		} catch (error) {
			threadsError = recordError(error);
			return null;
		} finally {
			threadsBusy = false;
		}
	}

	async function listThreads(storyId: string, viewerId: string): Promise<StoryThread[]> {
		threadsBusy = true;
		threadsError = "";
		const sid = storyId.trim();
		const vid = viewerId.trim();
		activeStoryId = sid;
		activeViewerId = vid;
		try {
			const rows = await commands.surfaceListThreadsV1(sid, vid);
			storyUnavailable = false;
			threads = rows;
			return rows;
		} catch (error) {
			threadsError = recordError(error);
			threads = [];
			return [];
		} finally {
			threadsBusy = false;
		}
	}

	async function handoffToScene(input: SceneHandoffInput): Promise<SceneHandoffResult | null> {
		handoffBusy = true;
		handoffError = "";
		handoffNotice = "";
		try {
			const res = await commands.surfaceHandoffToSceneV1({
				storyId: input.storyId.trim(),
				fromChannel: input.fromChannel.trim(),
				speakerIds: input.speakerIds.map(id => id.trim()).filter(Boolean),
				audienceIds: input.audienceIds.map(id => id.trim()).filter(Boolean),
				targetPlace: normalizeOptional(input.targetPlace),
				summaryNote: normalizeOptional(input.summaryNote),
				maxBridgeEvents: input.maxBridgeEvents ?? null,
				confirm: Boolean(input.confirm),
			});
			storyUnavailable = false;
			handoffResult = res;
			handoffNotice = res.confirmed
				? `Confirmed handoff -> scene event #${res.bridgeEvent?.seq ?? "?"} (${res.previewEvents.length} bridged)`
				: `Preview ready: ${res.previewEvents.length} eligible event(s) from ${res.fromChannel} (0 writes)`;
			return res;
		} catch (error) {
			handoffError = recordError(error);
			return null;
		} finally {
			handoffBusy = false;
		}
	}

	async function getReadView(storyId: string, viewerId: string): Promise<ReadViewSnapshot | null> {
		readViewBusy = true;
		readViewError = "";
		const sid = storyId.trim();
		const vid = viewerId.trim();
		activeStoryId = sid;
		activeViewerId = vid;
		try {
			const snap = await commands.readViewGetV1({ storyId: sid, viewerId: vid });
			storyUnavailable = false;
			readView = snap;
			return snap;
		} catch (error) {
			readViewError = recordError(error);
			return null;
		} finally {
			readViewBusy = false;
		}
	}

	async function upsertAnnotation(input: UpsertReadAnnotationInput): Promise<ReadAnnotation | null> {
		readViewBusy = true;
		readViewError = "";
		readViewNotice = "";
		try {
			const saved = await commands.readAnnotationUpsertV1({
				id: normalizeOptional(input.id),
				storyId: input.storyId.trim(),
				viewerId: input.viewerId.trim(),
				eventSeq: input.eventSeq.trim(),
				kind: input.kind,
				startOffset: input.startOffset ?? null,
				endOffset: input.endOffset ?? null,
				color: normalizeOptional(input.color),
				note: normalizeOptional(input.note),
			});
			storyUnavailable = false;
			readViewNotice = `Saved annotation ${saved.id} (${saved.kind}) on event #${saved.eventSeq}`;
			return saved;
		} catch (error) {
			readViewError = recordError(error);
			return null;
		} finally {
			readViewBusy = false;
		}
	}

	async function setProgress(input: SetReadProgressInput): Promise<ReadProgress | null> {
		readViewBusy = true;
		readViewError = "";
		readViewNotice = "";
		try {
			const saved = await commands.readProgressSetV1({
				storyId: input.storyId.trim(),
				viewerId: input.viewerId.trim(),
				lastReadSeq: input.lastReadSeq.trim(),
				chapterIndex: input.chapterIndex,
			});
			storyUnavailable = false;
			readViewNotice = `Progress updated for ${saved.viewerId}: seq #${saved.lastReadSeq} (ch ${saved.chapterIndex})`;
			return saved;
		} catch (error) {
			readViewError = recordError(error);
			return null;
		} finally {
			readViewBusy = false;
		}
	}

	async function upsertRoutine(input: UpsertRoutineInput): Promise<CharacterRoutine | null> {
		routineBusy = true;
		routineError = "";
		routineNotice = "";
		try {
			const saved = await commands.scheduleUpsertRoutineV1({
				id: normalizeOptional(input.id),
				storyId: input.storyId.trim(),
				personId: input.personId.trim(),
				channelScope: normalizeOptional(input.channelScope),
				weekdayMask: input.weekdayMask,
				startMinute: input.startMinute,
				endMinute: input.endMinute,
				status: input.status,
				place: input.place.trim(),
				label: input.label.trim(),
			});
			storyUnavailable = false;
			const next = routines.filter(r => r.id !== saved.id);
			next.push(saved);
			routines = next;
			routineNotice = `Saved routine ${saved.id} (${saved.status} ${saved.startMinute}-${saved.endMinute})`;
			return saved;
		} catch (error) {
			routineError = recordError(error);
			return null;
		} finally {
			routineBusy = false;
		}
	}

	async function setProactivePolicy(input: SetProactivePolicyInput): Promise<ProactivePolicy | null> {
		scheduleBusy = true;
		scheduleError = "";
		scheduleNotice = "";
		try {
			const saved = await commands.scheduleSetProactivePolicyV1({
				storyId: input.storyId.trim(),
				enabled: Boolean(input.enabled),
				quietStartMinute: input.quietStartMinute,
				quietEndMinute: input.quietEndMinute,
				minCooldownMs: input.minCooldownMs.trim(),
				busyDebounceMs: input.busyDebounceMs.trim(),
				maxDailyProactive: input.maxDailyProactive,
				chattinessMilli: input.chattinessMilli,
			});
			storyUnavailable = false;
			policy = saved;
			scheduleNotice = `Policy updated (enabled=${String(saved.enabled)}, maxDaily=${saved.maxDailyProactive})`;
			return saved;
		} catch (error) {
			scheduleError = recordError(error);
			return null;
		} finally {
			scheduleBusy = false;
		}
	}

	async function evaluateAndEnqueue(input: EvaluateProactiveInput): Promise<ProactiveEvalResult | null> {
		await ensureSubscribed();
		scheduleBusy = true;
		scheduleError = "";
		scheduleNotice = "";
		try {
			const res = await commands.scheduleEvaluateAndEnqueueV1({
				storyId: input.storyId.trim(),
				mode: input.mode,
				channel: normalizeOptional(input.channel),
				actorId: normalizeOptional(input.actorId),
				audienceIds: input.audienceIds.map(id => id.trim()).filter(Boolean),
				profileId: normalizeOptional(input.profileId),
				modelOverride: normalizeOptional(input.modelOverride),
				kind: input.kind ?? null,
				nowRealMs: input.nowRealMs ?? null,
				deterministicRollMilli: input.deterministicRollMilli ?? null,
			});
			storyUnavailable = false;
			lastEvalResult = res;
			for (const submitted of res.submittedTasks) {
				trackedTaskIds.add(submitted.task.id);
				applyProactiveTask(submitted.task);
			}
			scheduleNotice = `Eval (${input.mode}): decision=${res.decision} · routine=${res.routineStatus} · tasks=${res.submittedTasks.length}`;
			return res;
		} catch (error) {
			scheduleError = recordError(error);
			return null;
		} finally {
			scheduleBusy = false;
		}
	}

	async function listEvents(storyId: string, includeTerminal = true): Promise<ScheduledEvent[]> {
		scheduleBusy = true;
		scheduleError = "";
		includeTerminalEvents = includeTerminal;
		const sid = storyId.trim();
		activeStoryId = sid;
		try {
			const rows = await commands.scheduleListEventsV1(sid, includeTerminal);
			storyUnavailable = false;
			scheduledEvents = rows;
			return rows;
		} catch (error) {
			scheduleError = recordError(error);
			scheduledEvents = [];
			return [];
		} finally {
			scheduleBusy = false;
		}
	}

	async function cancelEvent(eventId: string): Promise<ScheduledEvent | null> {
		scheduleBusy = true;
		scheduleError = "";
		scheduleNotice = "";
		try {
			const updated = await commands.scheduleCancelEventV1(eventId.trim());
			storyUnavailable = false;
			scheduledEvents = scheduledEvents.map(ev => (ev.id === updated.id ? updated : ev));
			scheduleNotice = `Cancelled scheduled event ${updated.id} (status=${updated.status})`;
			return updated;
		} catch (error) {
			scheduleError = recordError(error);
			return null;
		} finally {
			scheduleBusy = false;
		}
	}

	return {
		get activeStoryId() { return activeStoryId; },
		set activeStoryId(v: string) { activeStoryId = v; },
		get activeViewerId() { return activeViewerId; },
		set activeViewerId(v: string) { activeViewerId = v; },

		get storyUnavailable() { return storyUnavailable; },

		get eraSettings() { return eraSettings; },
		get eraBusy() { return eraBusy; },
		get eraNotice() { return eraNotice; },
		get eraError() { return eraError; },

		get threads() { return threads; },
		get threadsBusy() { return threadsBusy; },
		get threadsNotice() { return threadsNotice; },
		get threadsError() { return threadsError; },

		get handoffResult() { return handoffResult; },
		get handoffBusy() { return handoffBusy; },
		get handoffNotice() { return handoffNotice; },
		get handoffError() { return handoffError; },

		get readView() { return readView; },
		get readViewBusy() { return readViewBusy; },
		get readViewNotice() { return readViewNotice; },
		get readViewError() { return readViewError; },

		get routines() { return routines; },
		get routineBusy() { return routineBusy; },
		get routineNotice() { return routineNotice; },
		get routineError() { return routineError; },

		get policy() { return policy; },
		get scheduledEvents() { return scheduledEvents; },
		get lastEvalResult() { return lastEvalResult; },
		get lastDeliverOutcome() { return lastDeliverOutcome; },
		get includeTerminalEvents() { return includeTerminalEvents; },
		get scheduleBusy() { return scheduleBusy; },
		get scheduleNotice() { return scheduleNotice; },
		get scheduleError() { return scheduleError; },

		start,
		destroy,
		waitForTaskCompletion,
		setEra,
		upsertThread,
		listThreads,
		handoffToScene,
		getReadView,
		upsertAnnotation,
		setProgress,
		upsertRoutine,
		setProactivePolicy,
		evaluateAndEnqueue,
		listEvents,
		cancelEvent,
	};
}

export type Phase5Store = ReturnType<typeof createPhase5Store>;
