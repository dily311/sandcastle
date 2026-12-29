import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AppWindow } from "$/app/frame.svelte";
import { commands, events } from "$/lib/bindings";
import type { NotifyOpenPayloadV1_Serialize as NotifyOpen } from "$/lib/bindings";
import type {
	CancelOutcomeV1_Serialize as CancelOutcome,
	DiagTailV1_Serialize as DiagTail,
	FakeTaskSpecV1_Deserialize as Spec,
	HealthSnapshotV1_Serialize as Health,
	IpcErrorV1,
	LinkPeerKindV1,
	LinkRoleV1,
	TaskEventV1_Serialize as TaskEvent,
	TaskRecordV1_Serialize as Task,
	TaskSnapshotV1_Serialize as Snapshot,
} from "$/lib/bindings";
import golden from "../../../plans/contracts/phase0-v1.fixtures.json?raw";
import { createPhase1MockState, phase1Fixtures } from "./phase1Mock";
import { createPhase2MockHandlers, phase2Fixtures } from "./phase2Mock";
import { createPhase3MockHandlers, phase3Fixtures } from "./phase3Mock";
import { createPhase4MockHandlers, phase4Fixtures } from "./phase4Mock";
import { canonicalPairChannel, createPhase5MockHandlers, phase5Fixtures } from "./phase5Mock";
import { createNotifyMockHandlers } from "./notifyMock";
import { createActionMockHandlers } from "./actionMock";
import { createArchiveMockHandlers } from "./archiveMock";
import { createMediaMockHandlers } from "./mediaMock";
import { createPagesMockHandlers } from "./pagesMock";
import { createPhoneMockHandlers } from "./phoneMock";
import { createExtrasMockHandlers } from "./extrasMock";
import { createHostMockHandlers } from "./hostMock";
import { createPricesMockHandlers } from "./pricesMock";
import { createScriptsMockHandlers } from "./scriptsMock";
import { createStage12MockHandlers } from "./stage12Mock";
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

export type RemoteConnectionState = "connected" | "reconnecting" | "disconnected";

export interface RemoteStoryEvent {
	kind: "storyChanged" | "visibilityChanged" | "restoreChanged";
	visibilityEpoch: string;
	restoreGeneration: string;
}

export interface RemoteSessionInfo {
	mode: "app" | "browser";
	hostId?: string;
	hostName: string;
	hostDeviceId: string;
	storyDatabaseId: string;
	role: LinkRoleV1;
	peerKind: LinkPeerKindV1;
	restoreGeneration: string;
	visibilityEpoch: string;
	viewPort: number;
}

export interface TaskTransport {
	/** The host session alone polls scheduled messages. */
	remote?: boolean;
	/** Active remote session metadata when running in Mode B. */
	remoteInfo?: RemoteSessionInfo;
	commands: typeof commands;
	events: {
		taskEvent: Pick<typeof events.taskEvent, "listen">;
		archiveProgressV1?: Pick<typeof events.archiveProgressV1, "listen">;
		storyEvent?: { listen: (cb: (event: { payload: RemoteStoryEvent }) => void) => Promise<() => void> };
		connectionState?: { listen: (cb: (state: RemoteConnectionState) => void) => Promise<() => void> };
	};
	/** A notification was pressed. */
	onOpen?: (cb: (target: NotifyOpen) => void) => Promise<() => void>;
	/** Only where the app has a window of its own. */
	window?: AppWindow;
	/** Releases underlying remote streams and timers when the mounted app is destroyed. */
	dispose?: () => void;
}

export function createTauriTransport(): TaskTransport {
	return {
		commands,
		events: { ...events, storyEvent: { listen: cb => listen<RemoteStoryEvent>("link://story-event", cb) } },
		onOpen: cb => listen<NotifyOpen>("notify:open", e => cb(e.payload)), window: /Android/.test(navigator.userAgent) ? undefined : desktopWindow() };
}
function desktopWindow(): AppWindow {
	const own = getCurrentWindow();
	return {
		framed: () => own.isDecorated(),
		maximized: () => own.isMaximized(),
		minimize: () => own.minimize(),
		toggleMaximize: () => own.toggleMaximize(),
		close: () => own.close(),
		onResized: cb => own.onResized(cb),
	};
}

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
	const specs = new Map<string, Spec>();
	const customRunners = new Map<string, (task: Task) => void>();
	const timers = new Map<string, ReturnType<typeof setTimeout>>();
	let serial = 0;

	function emit(payload: TaskEvent) {
		for (const listener of listeners) listener({ event: "task://event", id: 1, payload });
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
	const phase6Handlers = createPhase6MockHandlers(requireStoryReady, taskBridge);
	const notifyHandlers = createNotifyMockHandlers();

	// The preview has no native listener or secret store. Never simulate a successful pairing.
	const linkUnavailable = async (): Promise<never> => {
		throw { code: "LINK_NATIVE_REQUIRED", message: "Device Link requires Sandcastle", retryable: false } satisfies IpcErrorV1;
	};
	const emptied = new Set<string>();
	const musicUnavailable = async (): Promise<never> => {
		throw { code: "MUSIC_PLATFORM_UNSUPPORTED", message: "Music requires a native device", retryable: false };
	};
	const mock: typeof commands = {
		storyActiveBgmV1: async () => ({
			kind: "disabled",
			label: null,
			normalizedLabel: null,
			trackId: null,
			playlistId: null,
			fallback: null,
			lastSceneUid: null,
			lastSceneRev: null,
			visibilityEpoch: "0",
			restoreGeneration: "0",
		}),
		musicLibraryGetV1: async () => ({ version: 1, folders: [], tracks: [], playlists: [], localDefaultOverrides: {}, localCueOverrides: {} }),
		musicSettingsGetV1: async () => (await mock.appSettingsGetV1()).music,
		musicSettingsSetV1: async music => (await mock.appSettingsSetV1({ music })).music,
		musicPickFolderV1: async () => null,
		musicPickFilesV1: async () => [],
		musicFolderAddV1: musicUnavailable,
		musicFolderRemoveV1: musicUnavailable,
		musicFolderRescanV1: musicUnavailable,
		musicFolderScanCancelV1: async () => null,
		musicTrackAddLocalV1: musicUnavailable,
		musicTrackAddYoutubeV1: musicUnavailable,
		musicTrackUpdateV1: musicUnavailable,
		musicTrackRemoveV1: musicUnavailable,
		musicPlaylistUpsertV1: musicUnavailable,
		musicPlaylistRemoveV1: musicUnavailable,
		musicCueOverrideSetV1: musicUnavailable,
		musicDefaultOverrideSetV1: musicUnavailable,
		musicPruneMissingV1: musicUnavailable,
		musicStreamTokenV1: musicUnavailable,
		musicStreamTokenCheckV1: async () => "expired",
		musicStreamTokenRevokeV1: async () => null,
		musicYtBridgeUrlV1: musicUnavailable,
		musicYtOpenV1: musicUnavailable,
		musicYtControlV1: musicUnavailable,
		musicYtCloseV1: async () => null,
		musicOpenYoutubeExternalV1: musicUnavailable,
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
		...createExtrasMockHandlers(requireStoryReady),
		...createHostMockHandlers(() => mock),
		...createPagesMockHandlers(() => mock),
		...createPhoneMockHandlers(() => mock, emptied),
		...createArchiveMockHandlers(requireStoryReady),
		...createMediaMockHandlers(requireStoryReady),
		...createStage12MockHandlers(requireStoryReady),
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
		for (const { personId } of await mock.storyListCastV1(input.parentStoryId)) await mock.storyAddCastMemberV1(made.id, personId);
		return made;
	};
	return {
		commands: mock,
		events: { taskEvent: {
			listen: async (cb: Parameters<typeof events.taskEvent.listen>[0]) => {
				listeners.add(cb);
				return () => { listeners.delete(cb); };
			},
		} },
		emit,
	} satisfies TaskTransport & { emit: typeof emit };
}
