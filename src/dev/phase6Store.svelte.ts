import type {
	BackupExportInputV1_Deserialize,
	BackupExportResultV1,
	BackupInspectInputV1_Deserialize,
	BackupManifestV1_Serialize,
	BackupRestoreInputV1_Deserialize,
	BackupRestoreResultV1,
	BlobDataV1,
	BlobGetInputV1,
	BlobPutInputV1,
	BlobRecordV1_Serialize as BlobRecordV1,
	SyncConfigureInputV1_Deserialize,
	SyncConflictActionV1,
	SyncListConflictsInputV1_Deserialize,
	SyncMergeRecordV1_Serialize,
	SyncRunModeV1,
	SyncRunOutcomePayloadV1_Serialize,
	SyncStartInputV1_Deserialize,
	SyncStatusV1_Serialize,
	SyncTargetKindV1,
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

function isTerminalStatus(status: TaskRecord["status"]): boolean {
	return status === "completed" || status === "failed" || status === "cancelled" || status === "interrupted";
}

function isSyncTargetKind(value: unknown): value is SyncTargetKindV1 {
	return value === "none" || value === "folder" || value === "google_drive" || value === "lan_peer";
}

function isSyncRunMode(value: unknown): value is SyncRunModeV1 {
	return value === "full" || value === "push_only" || value === "pull_only";
}

export function parseSyncRunOutcome(
	resultText: string | null | undefined,
): SyncRunOutcomePayloadV1_Serialize | null {
	if (!resultText) return null;
	try {
		const parsed: unknown = JSON.parse(resultText);
		if (!parsed || typeof parsed !== "object") return null;
		const rec = parsed as Record<string, unknown>;
		if (
			typeof rec.syncRunId === "string" &&
			isSyncTargetKind(rec.targetKind) &&
			isSyncRunMode(rec.mode) &&
			typeof rec.blobsUploaded === "number" &&
			typeof rec.blobsDownloaded === "number" &&
			typeof rec.bundlesApplied === "number" &&
			typeof rec.idempotentSkips === "number" &&
			typeof rec.eventsMerged === "number" &&
			typeof rec.autoForksCreated === "number" &&
			typeof rec.editConflictsRecorded === "number" &&
			typeof rec.completedAtMs === "string"
		) {
			return {
				syncRunId: rec.syncRunId,
				targetKind: rec.targetKind,
				mode: rec.mode,
				pushedBundleSha256: typeof rec.pushedBundleSha256 === "string" ? rec.pushedBundleSha256 : null,
				piecesSent: typeof rec.piecesSent === "number" ? rec.piecesSent : 0,
				piecesReceived: typeof rec.piecesReceived === "number" ? rec.piecesReceived : 0,
				blobsUploaded: rec.blobsUploaded,
				blobsDownloaded: rec.blobsDownloaded,
				blobsRestored: typeof rec.blobsRestored === "number" ? rec.blobsRestored : 0,
				blobsLost: typeof rec.blobsLost === "number" ? rec.blobsLost : 0,
				bundlesApplied: rec.bundlesApplied,
				idempotentSkips: rec.idempotentSkips,
				eventsMerged: rec.eventsMerged,
				autoForksCreated: rec.autoForksCreated,
				editConflictsRecorded: rec.editConflictsRecorded,
				completedAtMs: rec.completedAtMs,
			};
		}
		return null;
	} catch {
		return null;
	}
}

export function createPhase6Store({ commands, events }: TaskTransport) {
	// Sync status & configuration
	let status = $state.raw<SyncStatusV1_Serialize | null>(null);
	let syncBusy = $state(false);
	let syncNotice = $state("");
	let syncError = $state("");
	let lastSyncTask = $state.raw<TaskRecord | null>(null);
	let lastSyncOutcome = $state.raw<SyncRunOutcomePayloadV1_Serialize | null>(null);

	// Conflicts
	let conflicts = $state.raw<SyncMergeRecordV1_Serialize[]>([]);
	let conflictsStoryFilter = $state("");
	let conflictsUnresolvedOnly = $state(true);
	let conflictsBusy = $state(false);
	let conflictsNotice = $state("");
	let conflictsError = $state("");

	// Blobs
	let lastBlobRecord = $state.raw<BlobRecordV1 | null>(null);
	let lastBlobData = $state.raw<BlobDataV1 | null>(null);
	let blobBusy = $state(false);
	let blobNotice = $state("");
	let blobError = $state("");

	// Backups
	let lastExportResult = $state.raw<BackupExportResultV1 | null>(null);
	let lastManifest = $state.raw<BackupManifestV1_Serialize | null>(null);
	let lastRestoreResult = $state.raw<BackupRestoreResultV1 | null>(null);
	let backupBusy = $state(false);
	let backupNotice = $state("");
	let backupError = $state("");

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

	function applySyncTask(task: TaskRecord) {
		taskCache.set(task.id, task);
		lastSyncTask = task;
		if (task.status === "completed") {
			const outcome = parseSyncRunOutcome(task.resultText);
			if (outcome) {
				lastSyncOutcome = outcome;
				syncNotice = `Sync completed (${outcome.syncRunId}, ${outcome.mode}) · merged=${outcome.eventsMerged} · up=${outcome.blobsUploaded} down=${outcome.blobsDownloaded}`;
			} else {
				syncNotice = `Sync task ${task.id} completed`;
			}
			void refreshStatus();
			void listConflicts({
				storyId: normalizeOptional(conflictsStoryFilter),
				unresolvedOnly: conflictsUnresolvedOnly,
			});
		} else if (task.status === "failed" && task.error) {
			syncError = `${task.error.code} · ${task.error.message}`;
		}
		if (isTerminalStatus(task.status)) notifyWaiters(task);
	}

	async function syncTrackedTask(taskId: string) {
		if (disposed || !trackedTaskIds.has(taskId)) return;
		try {
			const snapshot = await commands.taskSnapshotV1();
			const updated = snapshot.tasks.find(t => t.id === taskId);
			if (!updated) return;
			applySyncTask(updated);
		} catch (error) {
			syncError = recordError(error);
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
				syncError = `Event subscription failed · ${recordError(error)}`;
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

	async function refreshStatus(): Promise<SyncStatusV1_Serialize | null> {
		syncBusy = true;
		syncError = "";
		try {
			const next = await commands.syncGetStatusV1();
			storyUnavailable = false;
			status = next;
			return next;
		} catch (error) {
			syncError = recordError(error);
			return null;
		} finally {
			syncBusy = false;
		}
	}

	async function configureSync(
		input: SyncConfigureInputV1_Deserialize,
	): Promise<SyncStatusV1_Serialize | null> {
		syncBusy = true;
		syncError = "";
		syncNotice = "";
		try {
			const next = await commands.syncConfigureV1({
				targetKind: input.targetKind,
				folderPath: normalizeOptional(input.folderPath),
				driveClientId: normalizeOptional(input.driveClientId),
				driveAccountHint: normalizeOptional(input.driveAccountHint),
				passphrase: normalizeOptional(input.passphrase),
				driveTokenJson: normalizeOptional(input.driveTokenJson),
				clearPassphrase: Boolean(input.clearPassphrase),
				clearDriveToken: Boolean(input.clearDriveToken),
			});
			storyUnavailable = false;
			status = next;
			syncNotice = `Configured sync target=${next.targetKind} · passphrase=${String(next.hasPassphrase)} · token=${String(next.hasDriveToken)}`;
			return next;
		} catch (error) {
			syncError = recordError(error);
			return null;
		} finally {
			syncBusy = false;
		}
	}

	async function startSync(input: SyncStartInputV1_Deserialize): Promise<TaskRecord | null> {
		await ensureSubscribed();
		syncBusy = true;
		syncError = "";
		syncNotice = "";
		try {
			const task = await commands.syncStartV1({
				requestId: input.requestId.trim(),
				mode: input.mode,
				allowInitializeRemote: input.allowInitializeRemote ?? false,
			});
			storyUnavailable = false;
			trackedTaskIds.add(task.id);
			applySyncTask(task);
			if (!isTerminalStatus(task.status)) {
				syncNotice = `Started sync task ${task.id} (${input.mode})`;
			}
			return task;
		} catch (error) {
			syncError = recordError(error);
			return null;
		} finally {
			syncBusy = false;
		}
	}

	async function listConflicts(
		input: SyncListConflictsInputV1_Deserialize = {},
	): Promise<SyncMergeRecordV1_Serialize[]> {
		conflictsBusy = true;
		conflictsError = "";
		conflictsStoryFilter = input.storyId ?? "";
		conflictsUnresolvedOnly = input.unresolvedOnly ?? true;
		try {
			const rows = await commands.syncListConflictsV1({
				storyId: normalizeOptional(input.storyId),
				unresolvedOnly: input.unresolvedOnly ?? false,
			});
			storyUnavailable = false;
			conflicts = rows;
			return rows;
		} catch (error) {
			conflictsError = recordError(error);
			conflicts = [];
			return [];
		} finally {
			conflictsBusy = false;
		}
	}

	async function resolveConflict(
		conflictId: string,
		action: SyncConflictActionV1,
	): Promise<SyncMergeRecordV1_Serialize | null> {
		conflictsBusy = true;
		conflictsError = "";
		conflictsNotice = "";
		try {
			const resolved = await commands.syncResolveConflictV1({
				conflictId: conflictId.trim(),
				action,
			});
			storyUnavailable = false;
			conflictsNotice = `Resolved ${resolved.id} (${action})`;
			await Promise.all([
				refreshStatus(),
				listConflicts({
					storyId: normalizeOptional(conflictsStoryFilter),
					unresolvedOnly: conflictsUnresolvedOnly,
				}),
			]);
			return resolved;
		} catch (error) {
			conflictsError = recordError(error);
			return null;
		} finally {
			conflictsBusy = false;
		}
	}

	async function putBlob(input: BlobPutInputV1): Promise<BlobRecordV1 | null> {
		blobBusy = true;
		blobError = "";
		blobNotice = "";
		try {
			const record = await commands.blobPutV1({
				mimeType: input.mimeType.trim(),
				dataB64: input.dataB64.trim(),
			});
			storyUnavailable = false;
			lastBlobRecord = record;
			blobNotice = `Stored blob ${record.sha256.slice(0, 12)}… (${record.byteLen} B, ${record.mimeType})`;
			await refreshStatus();
			return record;
		} catch (error) {
			blobError = recordError(error);
			return null;
		} finally {
			blobBusy = false;
		}
	}

	async function getBlob(input: BlobGetInputV1): Promise<BlobDataV1 | null> {
		blobBusy = true;
		blobError = "";
		blobNotice = "";
		try {
			const data = await commands.blobGetV1({ sha256: input.sha256.trim() });
			storyUnavailable = false;
			lastBlobData = data;
			blobNotice = `Loaded blob ${data.sha256.slice(0, 12)}… (${data.byteLen} B, ${data.mimeType})`;
			return data;
		} catch (error) {
			blobError = recordError(error);
			lastBlobData = null;
			return null;
		} finally {
			blobBusy = false;
		}
	}

	async function exportBackup(
		input: BackupExportInputV1_Deserialize,
	): Promise<BackupExportResultV1 | null> {
		backupBusy = true;
		backupError = "";
		backupNotice = "";
		try {
			const result = await commands.backupExportV1({
				destPath: input.destPath.trim(),
				passphrase: normalizeOptional(input.passphrase),
			});
			storyUnavailable = false;
			lastExportResult = result;
			backupNotice = `Exported ${result.path} (${result.encrypted ? "encrypted" : "plain"}, ${result.byteLen} B)`;
			return result;
		} catch (error) {
			backupError = recordError(error);
			return null;
		} finally {
			backupBusy = false;
		}
	}

	async function inspectBackup(
		input: BackupInspectInputV1_Deserialize,
	): Promise<BackupManifestV1_Serialize | null> {
		backupBusy = true;
		backupError = "";
		backupNotice = "";
		try {
			const manifest = await commands.backupInspectV1({
				sourcePath: input.sourcePath.trim(),
				passphrase: normalizeOptional(input.passphrase),
			});
			storyUnavailable = false;
			lastManifest = manifest;
			backupNotice = `Manifest valid=${String(manifest.valid)} · schema=v${manifest.schemaVersion} · blobs=${manifest.blobsCount}`;
			return manifest;
		} catch (error) {
			backupError = recordError(error);
			lastManifest = null;
			return null;
		} finally {
			backupBusy = false;
		}
	}

	async function restoreBackup(
		input: BackupRestoreInputV1_Deserialize,
	): Promise<BackupRestoreResultV1 | null> {
		backupBusy = true;
		backupError = "";
		backupNotice = "";
		try {
			const result = await commands.backupRestoreV1({
				sourcePath: input.sourcePath.trim(),
				passphrase: normalizeOptional(input.passphrase),
				mode: input.mode,
				confirmReplace: input.confirmReplace ?? false,
			});
			storyUnavailable = false;
			lastRestoreResult = result;
			backupNotice = `Restored (${result.mode}) · events=${result.eventsRestored} · blobs=${result.blobsRestored}`;
			return result;
		} catch (error) {
			backupError = recordError(error);
			return null;
		} finally {
			backupBusy = false;
		}
	}

	return {
		get status() { return status; },
		get syncBusy() { return syncBusy; },
		get syncNotice() { return syncNotice; },
		get syncError() { return syncError; },
		get lastSyncTask() { return lastSyncTask; },
		get lastSyncOutcome() { return lastSyncOutcome; },

		get conflicts() { return conflicts; },
		get conflictsStoryFilter() { return conflictsStoryFilter; },
		get conflictsUnresolvedOnly() { return conflictsUnresolvedOnly; },
		get conflictsBusy() { return conflictsBusy; },
		get conflictsNotice() { return conflictsNotice; },
		get conflictsError() { return conflictsError; },

		get lastBlobRecord() { return lastBlobRecord; },
		get lastBlobData() { return lastBlobData; },
		get blobBusy() { return blobBusy; },
		get blobNotice() { return blobNotice; },
		get blobError() { return blobError; },

		get lastExportResult() { return lastExportResult; },
		get lastManifest() { return lastManifest; },
		get lastRestoreResult() { return lastRestoreResult; },
		get backupBusy() { return backupBusy; },
		get backupNotice() { return backupNotice; },
		get backupError() { return backupError; },

		get storyUnavailable() { return storyUnavailable; },

		start,
		destroy,
		waitForTaskCompletion,
		refreshStatus,
		configureSync,
		startSync,
		listConflicts,
		resolveConflict,
		putBlob,
		getBlob,
		exportBackup,
		inspectBackup,
		restoreBackup,
	};
}

export type Phase6Store = ReturnType<typeof createPhase6Store>;
