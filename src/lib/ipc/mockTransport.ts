import type { events, commands } from "$/lib/bindings";
import type {
	CancelOutcomeV1_Serialize as CancelOutcome,
	DiagTailV1_Serialize as DiagTail,
	EpubProgressV1 as EpubProgress,
	FakeTaskSpecV1_Deserialize as Spec,
	HealthSnapshotV1_Serialize as Health,
	IpcErrorV1,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as Task,
	TaskSnapshotV1_Serialize as Snapshot,
} from "$/lib/bindings";
import type { TaskTransport } from "./transport";
import golden from "../../../plans/contracts/phase0-v1.fixtures.json?raw";
import { createPhase1MockState, phase1Fixtures } from "./phase1Mock";
import { createPhase2MockHandlers, phase2Fixtures } from "./phase2Mock";
import { createPhase3MockHandlers, phase3Fixtures } from "./phase3Mock";
import { createPhase4MockHandlers, phase4Fixtures } from "./phase4Mock";
import { canonicalPairChannel, createPhase5MockHandlers, phase5Fixtures } from "./phase5Mock";
import { createMusicWidgetMock } from "./musicWidgetMock";
import { createShimejiMock } from "./shimejiMock";
import { createNotifyMockHandlers } from "./notifyMock";
import { createActionMockHandlers } from "./actionMock";
import { createArchiveMockHandlers } from "./archiveMock";
import { createEpubMockHandlers } from "./epubMock";
import { createAssistantMockHandlers } from "./assistantMock";
import { createMediaMockHandlers } from "./mediaMock";
import { createPagesMockHandlers } from "./pagesMock";
import { createPhoneMockHandlers } from "./phoneMock";
import { createExtrasMockHandlers } from "./extrasMock";
import { createGameMockHandlers } from "./gameMock";
import { createHostMockHandlers } from "./hostMock";
import { createPricesMockHandlers } from "./pricesMock";
import { createScriptsMockHandlers } from "./scriptsMock";
import { createStage12MockHandlers } from "./stage12Mock";
import { createMusicMockHandlers } from "./musicMock";
import { createPhase6MockHandlers, phase6Fixtures } from "./phase6Mock";

export {
	canonicalPairChannel,
	phase1Fixtures,
	phase2Fixtures,
	phase3Fixtures,
	phase4Fixtures,
	phase5Fixtures,
	phase6Fixtures,
};

export const fixtures: {
	healthStates: Record<"ready" | "initializationFailed" | "degraded", Health>;
	snapshot: Snapshot;
	cancelOutcomes: Record<"versionConflict" | "notFound", CancelOutcome>;
	errors: Record<"idempotencyConflict" | "riskAckRequired" | "engineUnavailable", IpcErrorV1>;
	events: TaskEvent[];
} = JSON.parse(golden);

interface MockFixtures {
	health?: Health;
	snapshot?: Snapshot;
	diag?: DiagTail;
}

const now = () => Date.now().toString();
const next = (value: string) => (BigInt(value) + 1n).toString();

// JSON property order and an omitted optional dispatch index do not change the input.
function fingerprint({ specVersion, scopeKey, behavior }: Spec) {
	const normalized = behavior.kind === "stream"
		? { ...behavior, dispatchBeforeChunk: behavior.dispatchBeforeChunk ?? null }
		: behavior;
	const fields = Object.entries(normalized).sort(([a], [b]) => a.localeCompare(b));
	return JSON.stringify([specVersion, scopeKey, fields]);
}

export function createMockTransport(initial: MockFixtures = {}) {
	const health = structuredClone(initial.health ?? fixtures.healthStates.ready);
	const snapshot = structuredClone(initial.snapshot ?? fixtures.snapshot);
	const diag: DiagTail = structuredClone(initial.diag ?? {
		logPath: null, panicCount: 0,
		entries: [{ timeMs: now(), source: "preview", level: "info", message: "Loaded Phase 0 fixtures" }],
	});
	const listeners = new Set<Parameters<typeof events.taskEvent.listen>[0]>();
	const epubProgressListeners = new Set<Parameters<typeof events.epubProgressV1.listen>[0]>();
	const specs = new Map<string, Spec>();
	const customRunners = new Map<string, (task: Task) => void>();
	const timers = new Map<string, ReturnType<typeof setTimeout>>();
	let serial = 0;

	function emit(payload: TaskEvent) {
		for (const listener of listeners) listener({ event: "task://event", id: 1, payload });
	}

	function emitEpubProgress(payload: EpubProgress) {
		for (const listener of epubProgressListeners) listener({ event: "epub-progress-v1", id: 1, payload });
	}

	function requireReady() {
		if (health.lifecycleState.phase !== "ready") throw fixtures.errors.engineUnavailable;
	}

	function requireStoryReady() {
		if (health.lifecycleState.phase !== "ready") throw structuredClone(phase1Fixtures.errors.storyStoreUnavailable);
	}

	function changed(task: Task) {
		snapshot.revision = next(snapshot.revision);
		task.updatedAtMs = now();
		health.activeWorkers = snapshot.tasks.filter(t => t.status === "running").length;
		health.pendingCount = snapshot.tasks.filter(t => t.status === "pending").length;
		health.availablePermits = Math.max(0, 4 - health.activeWorkers);
		emit({
			kind: "lifecycleChanged", databaseId: snapshot.databaseId, revision: snapshot.revision,
			taskId: task.id, attemptId: task.activeAttemptId, status: task.status, version: task.version,
		});
	}

	function finish(task: Task, status: "completed" | "failed" | "cancelled") {
		clearTimeout(timers.get(task.id));
		timers.delete(task.id);
		const attempt = task.attempts.find(a => a.id === task.activeAttemptId);
		if (attempt) {
			attempt.status = status;
			attempt.finishedAtMs = now();
			attempt.error = task.error;
			if (status === "completed" && attempt.dispatchState === "may_have_dispatched") {
				attempt.dispatchState = "confirmed";
			}
		}
		task.hasUnresolvedEffect = task.attempts.some(a => a.dispatchState === "may_have_dispatched");
		// Like the engine: a stopped reply with words may be kept.
		if (task.taskType === "generate_v1" && status !== "completed" && attempt?.checkpointText) task.keepEligibility = { canKeep: true, attemptId: attempt.id, mode: "reply" };
		task.status = status;
		task.version = next(task.version);
		task.activeAttemptId = null;
		snapshot.activeProgress = snapshot.activeProgress.filter(p => p.taskId !== task.id);
		changed(task);
		schedule();
	}

	function run(task: Task, { behavior }: Spec) {
		const attemptId = "mock-attempt-" + ++serial;
		task.status = "running";
		task.version = next(task.version);
		task.activeAttemptId = attemptId;
		const dispatch = behavior.kind === "stream" ? behavior.dispatchBeforeChunk === 0 : behavior.dispatchFirst;
		task.hasUnresolvedEffect ||= dispatch;
		task.attempts.push({
			id: attemptId, taskId: task.id, attemptNo: task.attempts.length + 1, status: "running",
			dispatchState: dispatch ? "may_have_dispatched" : "not_dispatched",
			checkpointSeq: "0", checkpointText: null, startedAtMs: now(), finishedAtMs: null, error: null,
		});
		changed(task);
		if (behavior.kind === "hangUntilCancel") return;
		if (behavior.kind === "stream") {
			const attempt = task.attempts[task.attempts.length - 1];
			let index = 0;
			const tick = () => {
				if (task.activeAttemptId !== attemptId) return;
				if (index === behavior.chunks.length) {
					task.resultText = attempt.checkpointText ?? "";
					finish(task, "completed");
					return;
				}
				if (index === behavior.dispatchBeforeChunk) {
					task.hasUnresolvedEffect = true;
					attempt.dispatchState = "may_have_dispatched";
				}
				attempt.checkpointText = (attempt.checkpointText ?? "") + behavior.chunks[index++];
				attempt.checkpointSeq = next(attempt.checkpointSeq);
				const progress = {
					taskId: task.id, attemptId, progressSeq: attempt.checkpointSeq,
					current: index, total: behavior.chunks.length, cumulativeText: attempt.checkpointText, reasoning: "",
				};
				snapshot.activeProgress = snapshot.activeProgress.filter(p => p.taskId !== task.id);
				snapshot.activeProgress.push(progress);
				changed(task);
				emit({ kind: "progressUpdated", databaseId: snapshot.databaseId, progress });
				timers.set(task.id, setTimeout(tick, behavior.chunkDelayMs));
			};
			timers.set(task.id, setTimeout(tick, behavior.chunkDelayMs));
			return;
		}
		timers.set(task.id, setTimeout(() => {
			if (task.activeAttemptId !== attemptId) return;
			if (behavior.kind === "succeed") {
				task.resultText = behavior.resultText;
				finish(task, "completed");
			} else {
				if (behavior.kind === "panic") {
					diag.panicCount++;
					diag.entries.push({ timeMs: now(), source: "worker", level: "error", message: behavior.message });
				}
				task.error = {
					code: behavior.kind === "panic" ? "WORKER_PANIC" : behavior.code,
					retryable: behavior.kind === "fail" && behavior.retryable, message: behavior.message,
				};
				finish(task, "failed");
			}
		}, behavior.delayMs));
	}

	function schedule() {
		for (const task of snapshot.tasks) {
			if (!health.availablePermits) break;
			if (task.status !== "pending") continue;
			const custom = customRunners.get(task.requestId);
			if (custom) {
				custom(task);
				continue;
			}
			// The golden records omit their original spec. Simulate a successful explicit retry.
			run(task, specs.get(task.requestId) ?? {
				specVersion: 1, scopeKey: task.scopeKey,
				behavior: { kind: "succeed", delayMs: 800, resultText: "", dispatchFirst: false },
			});
		}
	}

	function recoverable(id: string, version: string) {
		requireReady();
		const task = snapshot.tasks.find(t => t.id === id);
		if (!task || BigInt(version) !== BigInt(task.version) ||
			(task.status !== "failed" && task.status !== "interrupted")) {
			throw new Error("Task is no longer recoverable at this version");
		}
		return task;
	}

	const phase1State = createPhase1MockState(requireStoryReady);
	const taskBridge = {
		snapshot,
		timers,
		idempotencyConflictError: fixtures.errors.idempotencyConflict,
		nextSerial: () => ++serial,
		registerRunner: (requestId: string, runner: (task: Task) => void) => { customRunners.set(requestId, runner); },
		changed,
		finish,
		emit,
		schedule,
	};
	const phase2Handlers = createPhase2MockHandlers(requireStoryReady, phase1State, taskBridge);
	const phase3Handlers = createPhase3MockHandlers(requireStoryReady, phase1State);
	const phase4Handlers = createPhase4MockHandlers(requireStoryReady, phase1State, taskBridge);
	const phase5Handlers = createPhase5MockHandlers(requireStoryReady, phase1State, taskBridge);
	const imageReferences = async (includeDeleted: boolean): Promise<string> => JSON.stringify([
		phase1State.imageReferences(includeDeleted),
		await mock.libraryListV1(null, includeDeleted),
		await mock.musicLibraryGetV1(),
	]);
	const phase6Handlers = createPhase6MockHandlers(requireStoryReady, taskBridge, imageReferences);
	const notifyHandlers = createNotifyMockHandlers();

	// The preview has no native listener or secret store. Never simulate a successful pairing.
	const linkUnavailable = async (): Promise<never> => {
		throw { code: "LINK_NATIVE_REQUIRED", message: "Device Link requires Sandcastle", retryable: false } satisfies IpcErrorV1;
	};
	const emptied = new Set<string>();
	const mockSoloPreview = async (personId: string) => {
		const person = phase1State.getPerson(personId);
		if (!person || person.deletedAtMs || person.kind !== "character") throw new Error("VALIDATION_ERROR");
		const all = await mock.storyListV1(true);
		const storyIds: string[] = [];
		for (const story of all) {
			const meta = JSON.parse(story.metaJson);
			if (story.deletedAtMs || story.purged || !story.personaId || story.parentId || all.some(s => s.parentId === story.id) || meta.daily || meta.fromDaily || meta.hostId) continue;
			const permitted = (id: string | null) => id === personId || id === story.personaId;
			const cast = await mock.storyListCastV1(story.id);
			if (!cast.some(p => p.personId === personId) || cast.some(p => !permitted(p.personId))) continue;
			const events = phase1State.getTimelineSnapshot(story.id).events;
			if (events.some(e => e.purged || (e.actorId ? !permitted(e.actorId) : !!e.actorName) || e.audienceIds.some(id => !permitted(id)) || /^(group:|board:|feed$)/.test(e.channel))) continue;
			const rooms = await mock.surfaceListThreadsV1(story.id, story.personaId);
			if (rooms.some(r => r.surfaceKind === "group" || r.surfaceKind === "board" || r.participantIds.some(id => !permitted(id)))) continue;
			storyIds.push(story.id);
		}
		return { storyIds: storyIds.sort(), visibilityEpoch: all[0]?.visibilityEpoch ?? "1", restoreGeneration: all[0]?.restoreGeneration ?? "1" };
	};
	const mock: typeof commands = {
		storyPreviewSoloTrashV1: mockSoloPreview,
		storyTrashPersonWithSoloV1: async (personId, preview) => {
			const current = await mockSoloPreview(personId);
			if ((await mock.appSettingsGetV1()).deletePermanently) throw { code: "SOLO_STORIES_TRASH_REQUIRED", message: "SOLO_STORIES_TRASH_REQUIRED", retryable: false } satisfies IpcErrorV1;
			if (!preview.storyIds.length || JSON.stringify(current) !== JSON.stringify({ ...preview, storyIds: [...preview.storyIds].sort() })) throw { code: "SOLO_STORIES_CHANGED", message: "SOLO_STORIES_CHANGED", retryable: false } satisfies IpcErrorV1;
			// The native writer is atomic; the in-memory preview validates the whole fixture first.
			await phase1State.handlers.storySoftDeleteV1("story", preview.storyIds, preview.visibilityEpoch, preview.restoreGeneration);
			await phase1State.handlers.storySoftDeleteV1("person", [personId], preview.visibilityEpoch, preview.restoreGeneration);
			return null;
		},
		...createMusicMockHandlers(() => mock),
		...createActionMockHandlers(requireStoryReady, phase1State, taskBridge),
		deviceLinkStatusV1: async () => ({
			running: false, hostName: "Sandcastle", interfaces: [], lastBindAddrs: [],
			fixedPort: 37912, fixedViewPort: 37913, defaultRole: "chat",
			spkiSha256: null, peers: [], pendingBrowser: null, hosts: [],
		}),
		deviceLinkBootstrapHostV1: linkUnavailable,
		deviceLinkRpcCallV1: linkUnavailable,
		deviceLinkConnectRemoteV1: linkUnavailable,
		deviceLinkDisconnectRemoteV1: linkUnavailable,
		deviceLinkDiscoverLanV1: async () => [],
		deviceLinkEnsureLocalNetworkPermissionV1: async () => ({ granted: true, canAskAgain: false }),
		deviceLinkLanSyncInfoV1: linkUnavailable,
		deviceLinkHostMailboxPathV1: linkUnavailable,
		deviceLinkUpdateHostAddressesV1: linkUnavailable,
		sendScheduledReplyV1: async input => {
			requireStoryReady();
			const story = phase1State.getStory(input.storyId);
			if (!story?.personaId) throw new Error("INVALID_INPUT");
			const meta = JSON.parse(story.metaJson);
			const all: import("$/app/later.svelte").Later[] = meta.later ?? [];
			const draft = all.find(l => l.id === input.draftId && l.story === story.id);
			if (!draft || draft.legacyQuarantined || (draft.personaId && draft.personaId !== story.personaId)) throw new Error("INVALID_INPUT");
			meta.later = all.filter(l => l.id !== draft.id);
			await mock.storyUpdateV1({ id: story.id, metaJson: JSON.stringify(meta) });
			const common = { storyId: story.id, channel: draft.channel, audienceIds: [story.personaId, ...draft.to], attachments: draft.attachments,
				expectedVisibilityEpoch: input.expectedVisibilityEpoch, expectedRestoreGeneration: input.expectedRestoreGeneration };
			if (draft.reply && input.profileId) {
				await mock.generateStartV1({ ...common, profileId: input.profileId, modelOverride: input.modelOverride, requestId: draft.id, speakerIds: draft.to,
					userActorId: story.personaId, userMessageBody: draft.body, userMessageLiteral: draft.literalDraft, groupSecretFilter: draft.to.length > 1 });
			} else {
				await mock.sendUserMessageV1({ ...common, kind: "user", body: draft.body, actorId: story.personaId, literalDraft: !!draft.literalDraft });
			}
			return null;
		},
		deviceLinkStartHostV1: linkUnavailable,
		deviceLinkStopHostV1: linkUnavailable,
		deviceLinkCreatePairingV1: linkUnavailable,
		deviceLinkCancelPairingV1: linkUnavailable,
		deviceLinkApproveBrowserV1: linkUnavailable,
		deviceLinkRejectBrowserV1: linkUnavailable,
		deviceLinkRevokePeerV1: linkUnavailable,
		deviceLinkPairQrV1: linkUnavailable,
		deviceLinkPairManualV1: linkUnavailable,
		deviceLinkForgetHostV1: linkUnavailable,
		deviceLinkPingHostV1: linkUnavailable,
		deviceLinkProbeHostAddressV1: linkUnavailable,
		deviceLinkTransferStatusV1: async () => [],
		deviceLinkStartDownloadTransferV1: linkUnavailable,
		deviceLinkStartUploadTransferV1: linkUnavailable,
		deviceLinkCancelTransferV1: linkUnavailable,
		deviceLinkApproveUploadRestoreV1: linkUnavailable,
		deviceLinkRejectUploadRestoreV1: linkUnavailable,
		deviceLinkRequestSecretsDownloadV1: linkUnavailable,
		deviceLinkUploadSecretsV1: linkUnavailable,
		deviceLinkApproveSecretsGrantV1: linkUnavailable,
		deviceLinkApproveSecretsUploadV1: linkUnavailable,
		deviceLinkRejectSecretsGrantV1: linkUnavailable,
		deviceLinkRejectSecretsUploadV1: linkUnavailable,
		healthV1: async () => structuredClone(health),
		diagTailV1: async limit => structuredClone({ ...diag, entries: limit ? diag.entries.slice(-limit) : [] }),
		diagHeartbeatV1: async mounted => {
			if (mounted) health.frontendMountCount++;
			health.lastHeartbeatMs = now();
		},
		diagReportFrontendErrorV1: async entry => {
			diag.entries.push({ timeMs: now(), source: entry.kind, level: "error", message: entry.message });
		},
		taskSnapshotV1: async () => {
			requireReady();
			return structuredClone(snapshot);
		},
		taskRevisionV1: async () => {
			requireReady();
			return { databaseId: snapshot.databaseId, revision: snapshot.revision };
		},
		taskSubmitV1: async (requestId, spec) => {
			requireReady();
			const existing = snapshot.tasks.find(t => t.requestId === requestId);
			if (existing) {
				const original = specs.get(requestId);
				if (!original || fingerprint(original) !== fingerprint(spec)) {
					throw fixtures.errors.idempotencyConflict;
				}
				return { task: structuredClone(existing), deduplicated: true };
			}
			specs.set(requestId, structuredClone(spec));
			const task: Task = {
				id: "mock-task-" + ++serial, requestId, taskType: "fake", scopeKey: spec.scopeKey,
				specVersion: spec.specVersion, status: "pending", version: "1", activeAttemptId: null,
				hasUnresolvedEffect: false, resultText: null, error: null, attempts: [],
				createdAtMs: now(), updatedAtMs: now(), keepEligibility: null,
			};
			snapshot.tasks.unshift(task);
			changed(task);
			schedule();
			return { task: structuredClone(task), deduplicated: false };
		},
		taskCancelV1: async (id, version) => {
			requireReady();
			const task = snapshot.tasks.find(t => t.id === id);
			if (!task) return fixtures.cancelOutcomes.notFound;
			if (BigInt(task.version) !== BigInt(version)) {
				return { outcome: "versionConflict", currentVersion: task.version, currentStatus: task.status };
			}
			if (task.status === "cancelled" || task.status === "completed") {
				return { outcome: "alreadyTerminal", status: task.status, task: structuredClone(task) };
			}
			if (task.status === "interrupted" || task.status === "failed") {
				return { outcome: "alreadyInterrupted", task: structuredClone(task) };
			}
			finish(task, "cancelled");
			return { outcome: "cancelled", task: structuredClone(task) };
		},
		taskResumeV1: async (id, version, acknowledgeRisk) => {
			const task = recoverable(id, version);
			if (task.hasUnresolvedEffect && !acknowledgeRisk) throw fixtures.errors.riskAckRequired;
			task.status = "pending";
			task.version = next(task.version);
			task.error = null;
			changed(task);
			schedule();
			return structuredClone(task);
		},
		taskDismissV1: async (id, version) => {
			const task = recoverable(id, version);
			finish(task, "cancelled");
			return structuredClone(task);
		},
		...phase1State.handlers,
		...phase2Handlers,
		...phase3Handlers,
		...phase4Handlers,
		...phase5Handlers,
		...phase6Handlers,
		...notifyHandlers,
		...createShimejiMock(),
		...createMusicWidgetMock(),
		...createExtrasMockHandlers(requireStoryReady, phase1State, phase6Handlers, imageReferences),
		storySoftDeleteV1: async (...args) => {
			const result = await phase1State.handlers.storySoftDeleteV1(...args);
			if (args[0] === "person" && (await mock.appSettingsGetV1()).deletePermanently) {
				await mock.trashPurgeV1({ scope: "items", items: args[1].map(id => ({ entityKind: "person", id })) }, null, null);
				result.permanent = true;
			}
			return result;
		},
		...createHostMockHandlers(() => mock),
		...createGameMockHandlers(() => mock, phase1State.setEventMeta),
		...createPagesMockHandlers(() => mock),
		...createPhoneMockHandlers(() => mock, emptied),
		...createArchiveMockHandlers(requireStoryReady, async storyId => (await mock.storyListV1(false)).find(s => s.id === storyId)?.metaJson ?? "{}"),
		...createEpubMockHandlers(requireStoryReady, () => mock, emitEpubProgress),
		...createAssistantMockHandlers(requireStoryReady, () => mock, ({ requestId, taskType, scopeKey, onRun }) => {
			const existing = snapshot.tasks.find(t => t.requestId === requestId);
			if (existing) return { task: structuredClone(existing), deduplicated: true };
			const task: Task = {
				id: "mock-task-" + ++serial,
				requestId,
				taskType,
				scopeKey,
				specVersion: 1,
				status: "pending",
				version: "1",
				activeAttemptId: null,
				hasUnresolvedEffect: false,
				resultText: null,
				error: null,
				attempts: [],
				createdAtMs: now(),
				updatedAtMs: now(),
				keepEligibility: null,
			};
			snapshot.tasks.unshift(task);
			customRunners.set(requestId, current => {
				customRunners.delete(requestId);
				run(current, {
					specVersion: 1, scopeKey,
					behavior: { kind: "hangUntilCancel", dispatchFirst: false, cooperative: true },
				});
				const attempt = current.activeAttemptId;
				timers.set(current.id, setTimeout(() => {
					if (current.activeAttemptId !== attempt) return;
					onRun(current);
					finish(current, "completed");
				}, 0));
			});
			changed(task);
			schedule();
			return { task: structuredClone(task), deduplicated: false };
		}),
		...createMediaMockHandlers(requireStoryReady),
		...createStage12MockHandlers(requireStoryReady, () => mock.storyListV1(false)),
		...createPricesMockHandlers(requireStoryReady, phase1State),
		...createScriptsMockHandlers(requireStoryReady, input => mock.storyAppendEventV1({ ...input, uid: null, place: null, atMs: null })),
	};
	const { surfaceListThreadsV1: list, surfaceUpsertThreadV1: upsert } = mock;
	mock.surfaceListThreadsV1 = async (...asked) => (await list(...asked)).filter(room => !emptied.has(room.id));
	mock.surfaceUpsertThreadV1 = async input => {
		const room = await upsert(input);
		emptied.delete(room.id);
		return room;
	};
	// The engine gives a branch the cast of its parent.
	const { storyForkV1: fork } = mock;
	mock.storyForkV1 = async input => {
		const made = await fork(input);
		const cast = await mock.storyListCastV1(input.parentStoryId);
		for (const { personId } of cast) await mock.storyAddCastMemberV1(made.id, personId);
		const parent = (await mock.storyListV1(false)).find(s => s.id === input.parentStoryId)!;
		const meta = JSON.parse(parent.metaJson);
		const owners = [...cast.map(p => p.personId), meta.hostId].filter(Boolean);
		const panels = await mock.libraryListV1("status_panel", false);
		const mapped = new Map<string, string>();
		for (const item of panels.filter(p => p.scope === "story" && p.scopeId === parent.id)) {
			const copy = await mock.libraryUpsertV1({ id: null, kind: item.kind, name: item.name, scope: "story", scopeId: made.id, enabled: item.enabled, sortOrder: item.sortOrder, dataJson: item.dataJson, rawJson: item.rawJson });
			mapped.set(item.id, copy.id);
		}
		if (!("statusDisplays" in meta)) return made;
		const statusDisplays = Array.isArray(meta.statusDisplays) ? meta.statusDisplays.flatMap((display: { panelId: string }) => {
			const panel = panels.find(p => p.id === display?.panelId && p.enabled && (p.scope === "global" || (p.scope === "character" && owners.includes(p.scopeId)) || (p.scope === "story" && p.scopeId === parent.id)));
			return panel ? [{ ...display, panelId: mapped.get(panel.id) ?? panel.id }] : [];
		}) : meta.statusDisplays;
		return mock.storyUpdateV1({ id: made.id, metaJson: JSON.stringify({ ...JSON.parse(made.metaJson), statusDisplays }) });
	};
	return {
		commands: mock,
		events: {
			taskEvent: {
				listen: async (cb: Parameters<typeof events.taskEvent.listen>[0]) => {
					listeners.add(cb);
					return () => { listeners.delete(cb); };
				},
			},
			epubProgressV1: {
				listen: async (cb: Parameters<typeof events.epubProgressV1.listen>[0]) => {
					epubProgressListeners.add(cb);
					return () => { epubProgressListeners.delete(cb); };
				},
			},
		},
		emit,
		emitEpubProgress,
	} satisfies TaskTransport & { emit: typeof emit; emitEpubProgress: typeof emitEpubProgress };
}
