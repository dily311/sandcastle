import type {
	BackupExportResultV1_Serialize,
	BackupManifestV1_Serialize,
	BackupRestoreModeV1,
	BackupRestoreResultV1,
	BlobDataV1,
	BlobRecordV1_Serialize as BlobRecordV1,
	IpcErrorV1,
	SyncConflictActionV1,
	SyncConfigureInputV1_Deserialize,
	SyncListConflictsInputV1_Deserialize,
	SyncMergeRecordV1_Serialize,
	SyncRunModeV1,
	SyncRunOutcomePayloadV1_Serialize,
	SyncStartInputV1_Deserialize,
	SyncStatusV1_Serialize,
	SyncTargetKindV1,
	TaskRecordV1_Serialize as Task,
	commands,
} from "$/lib/bindings";
import phase6Golden from "../../../plans/contracts/phase6-v1.fixtures.json?raw";
import type { Phase2TaskBridge } from "./phase2Mock";

export interface Phase6Fixtures {
	syncStatus: SyncStatusV1_Serialize;
	configureInput: SyncConfigureInputV1_Deserialize;
	startInput: SyncStartInputV1_Deserialize;
	runOutcome: SyncRunOutcomePayloadV1_Serialize;
	listConflictsInput: SyncListConflictsInputV1_Deserialize;
	conflicts: SyncMergeRecordV1_Serialize[];
	resolveConflictInput: {
		conflictId: string;
		action: SyncConflictActionV1;
	};
	blobPutInput: {
		mimeType: string;
		dataB64: string;
	};
	blobRecord: BlobRecordV1;
	blobGetInput: {
		sha256: string;
	};
	blobData: BlobDataV1;
	backupExportInput: {
		destPath: string;
		passphrase: string | null;
	};
	backupExportResult: BackupExportResultV1_Serialize;
	backupInspectInput: {
		sourcePath: string;
		passphrase: string | null;
	};
	backupManifest: BackupManifestV1_Serialize;
	backupRestoreInput: {
		sourcePath: string;
		passphrase: string | null;
		mode: BackupRestoreModeV1;
		confirmReplace: boolean | null;
	};
	backupRestoreResult: BackupRestoreResultV1;
	errors: {
		syncNotConfigured: IpcErrorV1;
		syncRemoteNotInitialized: IpcErrorV1;
		syncPassphraseMismatch: IpcErrorV1;
		syncConflictNotFound: IpcErrorV1;
		blobNotFound: IpcErrorV1;
		backupPassphraseRequired: IpcErrorV1;
		restoreBlockedActiveTasks: IpcErrorV1;
	};
}

export const phase6Fixtures: Phase6Fixtures = JSON.parse(phase6Golden);
phase6Fixtures.blobRecord.inTrash = false;

type Phase6Commands = Pick<
	typeof commands,
	| "syncGetStatusV1"
	| "syncPickFolderV1"
	| "syncConfigureV1"
	| "syncStartV1"
	| "syncListConflictsV1"
	| "syncResolveConflictV1"
	| "blobPutV1"
	| "blobThumbnailV1"
	| "blobGetV1"
	| "blobListImagesV1"
	| "blobDeleteV1"
	| "backupExportV1"
	| "backupInspectV1"
	| "backupRestoreV1"
>;

const TARGET_KINDS = new Set<SyncTargetKindV1>(["none", "folder", "google_drive", "lan_peer"]);
const SYNC_MODES = new Set<SyncRunModeV1>(["full", "push_only", "pull_only"]);
const CONFLICT_ACTIONS = new Set<SyncConflictActionV1>([
	"mark_resolved",
	"keep_original_soft_delete_fork",
	"keep_fork_soft_delete_original",
]);
const RESTORE_MODES = new Set<BackupRestoreModeV1>(["merge", "replace"]);

const nowMs = () => Date.now().toString();
const nextBig = (value: string) => (BigInt(value) + 1n).toString();

function normOpt(value: string | null | undefined): string | null {
	if (value === null || value === undefined) return null;
	const trimmed = value.trim();
	return trimmed.length > 0 ? trimmed : null;
}

function validationError(message: string): never {
	throw { code: "VALIDATION_ERROR", message, retryable: false } satisfies IpcErrorV1;
}

function requireText(value: string | null | undefined, field: string): string {
	const trimmed = (value ?? "").trim();
	if (!trimmed) {
		validationError(`${field} must not be empty`);
	}
	return trimmed;
}

const SHA256_K = [
	0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
	0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
	0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
	0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
	0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
	0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
	0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
	0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

function rotr(x: number, n: number): number {
	return (x >>> n) | (x << (32 - n));
}

function sha256HexBytes(bytes: Uint8Array): string {
	const bitLen = bytes.length * 8;
	const paddedLen = Math.ceil((bytes.length + 9) / 64) * 64;
	const padded = new Uint8Array(paddedLen);
	padded.set(bytes);
	padded[bytes.length] = 0x80;
	const view = new DataView(padded.buffer);
	view.setUint32(paddedLen - 8, Math.floor(bitLen / 0x1_0000_0000), false);
	view.setUint32(paddedLen - 4, bitLen >>> 0, false);

	let h0 = 0x6a09e667;
	let h1 = 0xbb67ae85;
	let h2 = 0x3c6ef372;
	let h3 = 0xa54ff53a;
	let h4 = 0x510e527f;
	let h5 = 0x9b05688c;
	let h6 = 0x1f83d9ab;
	let h7 = 0x5be0cd19;

	const w = new Uint32Array(64);
	for (let offset = 0; offset < paddedLen; offset += 64) {
		for (let i = 0; i < 16; i++) w[i] = view.getUint32(offset + i * 4, false);
		for (let i = 16; i < 64; i++) {
			const s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >>> 3);
			const s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >>> 10);
			w[i] = (w[i - 16] + s0 + w[i - 7] + s1) >>> 0;
		}
		let a = h0;
		let b = h1;
		let c = h2;
		let d = h3;
		let e = h4;
		let f = h5;
		let g = h6;
		let h = h7;
		for (let i = 0; i < 64; i++) {
			const S1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
			const ch = (e & f) ^ (~e & g);
			const temp1 = (h + S1 + ch + SHA256_K[i] + w[i]) >>> 0;
			const S0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
			const maj = (a & b) ^ (a & c) ^ (b & c);
			const temp2 = (S0 + maj) >>> 0;
			h = g;
			g = f;
			f = e;
			e = (d + temp1) >>> 0;
			d = c;
			c = b;
			b = a;
			a = (temp1 + temp2) >>> 0;
		}
		h0 = (h0 + a) >>> 0;
		h1 = (h1 + b) >>> 0;
		h2 = (h2 + c) >>> 0;
		h3 = (h3 + d) >>> 0;
		h4 = (h4 + e) >>> 0;
		h5 = (h5 + f) >>> 0;
		h6 = (h6 + g) >>> 0;
		h7 = (h7 + h) >>> 0;
	}
	return [h0, h1, h2, h3, h4, h5, h6, h7].map(n => n.toString(16).padStart(8, "0")).join("");
}

function sha256Hex(input: string): string {
	return sha256HexBytes(new TextEncoder().encode(input));
}

function deriveKeyFingerprint(passphrase: string): string {
	return sha256Hex(`sc-sync-key-v1:${passphrase}`).slice(0, 16);
}

function decodeBase64(b64: string): Uint8Array {
	const cleaned = b64.trim();
	if (!cleaned) validationError("dataB64 must not be empty");
	try {
		const binary = atob(cleaned);
		const bytes = new Uint8Array(binary.length);
		for (let i = 0; i < binary.length; i++) {
			bytes[i] = binary.charCodeAt(i);
		}
		return bytes;
	} catch {
		validationError("dataB64 must be valid base64");
	}
}

interface StoredBlob {
	record: BlobRecordV1;
	dataB64: string;
}

interface MockBackupArchive {
	encrypted: boolean;
	passphraseHash: string | null;
	exportResult: BackupExportResultV1_Serialize;
	manifest: BackupManifestV1_Serialize;
}

export function createPhase6MockHandlers(
	requireStoryReady: () => void,
	bridge: Phase2TaskBridge,
	imageReferences: (includeDeleted: boolean) => Promise<string>,
): Phase6Commands {
	const status: SyncStatusV1_Serialize = structuredClone(phase6Fixtures.syncStatus);
	// Secrets are hashed only — raw passphrase/OAuth tokens are never stored in status or returned.
	let passphraseHash: string | null = phase6Fixtures.syncStatus.hasPassphrase
		? sha256Hex(`sc-sync-secret:${phase6Fixtures.configureInput.passphrase ?? ""}`)
		: null;
	let hasDriveToken = phase6Fixtures.syncStatus.hasDriveToken;
	let remoteInitialized = true;
	let remoteKeyFingerprint: string | null = status.keyFingerprint;
	let syncRunSerial = 1;

	const conflicts: SyncMergeRecordV1_Serialize[] = phase6Fixtures.conflicts.map(c => structuredClone(c));

	const blobs = new Map<string, StoredBlob>();
	blobs.set(phase6Fixtures.blobRecord.sha256, {
		record: structuredClone(phase6Fixtures.blobRecord),
		dataB64: phase6Fixtures.blobData.dataB64,
	});
	// Seed a second tiny note blob so initial blobs.size matches fixture localBlobCount (2).
	const seedText = "sandcastle-v3-seed-blob";
	const seedBytes = new TextEncoder().encode(seedText);
	const seedSha = sha256HexBytes(seedBytes);
	blobs.set(seedSha, {
		record: {
			inTrash: false,
			sha256: seedSha,
			mimeType: "text/plain",
			byteLen: seedBytes.length,
			createdAt: phase6Fixtures.blobRecord.createdAt,
		},
		dataB64: btoa(seedText),
	});

	const backups = new Map<string, MockBackupArchive>();
	backups.set(phase6Fixtures.backupExportInput.destPath, {
		encrypted: phase6Fixtures.backupManifest.encrypted,
		passphraseHash: phase6Fixtures.backupExportInput.passphrase
			? sha256Hex(`sc-backup-secret:${phase6Fixtures.backupExportInput.passphrase}`)
			: null,
		exportResult: structuredClone(phase6Fixtures.backupExportResult),
		manifest: structuredClone(phase6Fixtures.backupManifest),
	});

	function snapshotStatus(): SyncStatusV1_Serialize {
		status.hasPassphrase = passphraseHash !== null;
		status.hasDriveToken = hasDriveToken;
		status.localBlobCount = blobs.size;
		status.unresolvedConflictCount = conflicts.filter(c => !c.resolved).length;
		return structuredClone(status);
	}

	function runSyncTask(task: Task, mode: SyncRunModeV1) {
		const attemptId = "sync-attempt-" + bridge.nextSerial();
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
				const completedAtMs = nowMs();
				const syncRunId = `sync-run-${String(++syncRunSerial).padStart(3, "0")}`;
				remoteInitialized = true;
				remoteKeyFingerprint = status.keyFingerprint;

				const outcome: SyncRunOutcomePayloadV1_Serialize = {
					syncRunId,
					targetKind: status.targetKind,
					mode,
					pushedBundleSha256:
						mode === "pull_only" ? null : sha256Hex(`bundle:${syncRunId}:${completedAtMs}`),
					piecesSent: mode === "pull_only" ? 0 : 1,
					piecesReceived: mode === "push_only" ? 0 : 1,
					blobsUploaded: mode === "pull_only" ? 0 : Math.min(blobs.size, 1),
					blobsDownloaded: mode === "push_only" ? 0 : 1,
					blobsRestored: 0,
					blobsLost: 0,
					bundlesApplied: mode === "push_only" ? 0 : 1,
					idempotentSkips: 0,
					eventsMerged: mode === "push_only" ? 0 : 2,
					autoForksCreated: 0,
					editConflictsRecorded: 0,
					completedAtMs,
				};

				status.lastSyncAtMs = completedAtMs;
				status.lastSyncStatus = "ok";
				status.lastSyncError = null;
				task.resultText = JSON.stringify(outcome);
				bridge.finish(task, "completed");
			}, 15),
		);
	}

	function verifyArchivePassphrase(archive: MockBackupArchive, rawPassphrase: string | null | undefined) {
		if (!archive.encrypted) return;
		const provided = normOpt(rawPassphrase);
		if (!provided || sha256Hex(`sc-backup-secret:${provided}`) !== archive.passphraseHash) {
			throw structuredClone(phase6Fixtures.errors.backupPassphraseRequired);
		}
	}

	return {
		syncPickFolderV1: async () => null,
		syncGetStatusV1: async () => {
			requireStoryReady();
			return snapshotStatus();
		},

		syncConfigureV1: async input => {
			requireStoryReady();
			if (!TARGET_KINDS.has(input.targetKind)) {
				validationError(`Unsupported targetKind "${String(input.targetKind)}"`);
			}

			const prevTargetKind = status.targetKind;
			const prevFolder = status.folderPath;
			const prevDriveClient = status.driveClientId;
			const prevLanKey = status.lanTargetKey ?? null;

			const nextFolder = normOpt(input.folderPath);
			const nextDriveClient = normOpt(input.driveClientId);
			const nextDriveHint = normOpt(input.driveAccountHint);
			const nextLanPeerId = normOpt(input.lanPeerId);
			const nextLanTargetKey = normOpt(input.lanTargetKey);

			// As the engine does: a place has to be told before it is kept.
			if (input.targetKind === "folder" && !nextFolder && !status.folderPath) validationError("folderPath is required");
			if (input.targetKind === "google_drive" && !nextDriveClient && !status.driveClientId) validationError("driveClientId is required");
			if (input.targetKind === "lan_peer" && ((!nextLanPeerId && !status.lanPeerId) || (!nextLanTargetKey && !status.lanTargetKey))) {
				validationError("lanPeerId and lanTargetKey are required");
			}

			status.targetKind = input.targetKind;
			if (input.targetKind === "none") {
				remoteInitialized = false;
				remoteKeyFingerprint = null;
			} else if (input.targetKind === "folder") {
				status.folderPath = nextFolder ?? status.folderPath;
				if (prevTargetKind !== "folder" || prevFolder !== status.folderPath) {
					remoteInitialized = false;
					remoteKeyFingerprint = null;
				}
			} else if (input.targetKind === "lan_peer") {
				status.lanPeerId = nextLanPeerId ?? status.lanPeerId;
				status.lanTargetKey = nextLanTargetKey ?? status.lanTargetKey;
				if (prevTargetKind !== "lan_peer" || prevLanKey !== status.lanTargetKey) {
					remoteInitialized = false;
					remoteKeyFingerprint = null;
				}
			} else {
				status.driveClientId = nextDriveClient ?? status.driveClientId;
				if (input.driveAccountHint !== undefined) {
					status.driveAccountHint = nextDriveHint;
				}
				if (prevTargetKind !== "google_drive" || prevDriveClient !== status.driveClientId) {
					remoteInitialized = false;
					remoteKeyFingerprint = null;
				}
			}

			if (input.clearPassphrase) {
				passphraseHash = null;
				status.keyFingerprint = null;
			} else {
				const rawPassphrase = normOpt(input.passphrase);
				if (rawPassphrase) {
					passphraseHash = sha256Hex(`sc-sync-secret:${rawPassphrase}`);
					status.keyFingerprint = deriveKeyFingerprint(rawPassphrase);
				}
			}

			if (input.clearDriveToken) {
				hasDriveToken = false;
			} else if (normOpt(input.driveTokenJson)) {
				hasDriveToken = true;
			}

			return snapshotStatus();
		},

		syncStartV1: async input => {
			requireStoryReady();
			const requestId = requireText(input.requestId, "requestId");
			if (!SYNC_MODES.has(input.mode)) {
				validationError(`Unsupported sync mode "${String(input.mode)}"`);
			}

			const existing = bridge.snapshot.tasks.find(t => t.requestId === requestId);
			if (existing) {
				return structuredClone(existing);
			}

			const targetReady =
				(status.targetKind === "folder" && Boolean(status.folderPath)) ||
				(status.targetKind === "google_drive" && Boolean(status.driveClientId) && hasDriveToken) ||
				(status.targetKind === "lan_peer" && Boolean(status.lanPeerId) && Boolean(status.lanTargetKey));
			if (!targetReady || passphraseHash === null) {
				throw structuredClone(phase6Fixtures.errors.syncNotConfigured);
			}

			if (!remoteInitialized && input.allowInitializeRemote !== true) {
				throw structuredClone(phase6Fixtures.errors.syncRemoteNotInitialized);
			}

			if (
				remoteInitialized &&
				remoteKeyFingerprint !== null &&
				status.keyFingerprint !== remoteKeyFingerprint
			) {
				throw structuredClone(phase6Fixtures.errors.syncPassphraseMismatch);
			}

			const task: Task = {
				id: "mock-sync-" + bridge.nextSerial(),
				requestId,
				taskType: "sync_run_v1",
				scopeKey: "sync:global",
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
			bridge.registerRunner(requestId, t => runSyncTask(t, input.mode));
			bridge.snapshot.tasks.unshift(task);
			bridge.changed(task);
			bridge.schedule();
			return structuredClone(task);
		},

		syncListConflictsV1: async input => {
			requireStoryReady();
			const storyFilter = normOpt(input.storyId);
			const unresolvedOnly = Boolean(input.unresolvedOnly);
			return conflicts
				.filter(c => (!storyFilter || c.storyId === storyFilter) && (!unresolvedOnly || !c.resolved))
				.sort((a, b) => {
					const ta = BigInt(a.createdAt);
					const tb = BigInt(b.createdAt);
					if (ta !== tb) return ta > tb ? -1 : 1;
					return a.id.localeCompare(b.id);
				})
				.map(c => structuredClone(c));
		},

		syncResolveConflictV1: async input => {
			requireStoryReady();
			const conflictId = requireText(input.conflictId, "conflictId");
			if (!CONFLICT_ACTIONS.has(input.action)) {
				validationError(`Unsupported conflict action "${String(input.action)}"`);
			}
			const record = conflicts.find(c => c.id === conflictId);
			if (!record) {
				throw structuredClone(phase6Fixtures.errors.syncConflictNotFound);
			}
			record.resolved = true;
			record.resolvedAt = nowMs();
			return structuredClone(record);
		},

		blobPutV1: async input => {
			requireStoryReady();
			const mimeType = requireText(input.mimeType, "mimeType");
			const bytes = decodeBase64(input.dataB64);
			const sha256 = sha256HexBytes(bytes);
			const existing = blobs.get(sha256);
			if (existing) {
				return structuredClone(existing.record);
			}
			const record: BlobRecordV1 = {
				inTrash: false,
				sha256,
				mimeType,
				byteLen: bytes.length,
				createdAt: nowMs(),
			};
			blobs.set(sha256, {
				record,
				dataB64: input.dataB64.trim(),
			});
			status.localBlobCount = blobs.size;
			return structuredClone(record);
		},

		blobListImagesV1: async () => {
			requireStoryReady();
			const [live, all] = await Promise.all([imageReferences(false), imageReferences(true)]);
			return [...blobs.values()].filter(({ record }) => record.mimeType.startsWith("image/")).map(({ record }) => ({
				...record, inTrash: all.includes(record.sha256) && !live.includes(record.sha256),
			})).reverse();
		},

		blobDeleteV1: async sha256 => {
			requireStoryReady();
			if (!blobs.delete(sha256)) throw structuredClone(phase6Fixtures.errors.blobNotFound);
			return null;
		},

		blobThumbnailV1: async input => {
			requireStoryReady();
			const sha256 = requireText(input.sha256, "sha256").toLowerCase();
			const entry = blobs.get(sha256);
			if (!entry) {
				throw structuredClone(phase6Fixtures.errors.blobNotFound);
			}
			return {
				sha256: entry.record.sha256,
				mimeType: entry.record.mimeType,
				byteLen: entry.record.byteLen,
				dataB64: entry.dataB64,
			};
		},

		blobGetV1: async input => {
			requireStoryReady();
			const sha256 = requireText(input.sha256, "sha256").toLowerCase();
			const entry = blobs.get(sha256);
			if (!entry) {
				throw structuredClone(phase6Fixtures.errors.blobNotFound);
			}
			return {
				sha256: entry.record.sha256,
				mimeType: entry.record.mimeType,
				byteLen: entry.record.byteLen,
				dataB64: entry.dataB64,
			};
		},

		backupExportV1: async input => {
			requireStoryReady();
			const destPath = requireText(input.destPath, "destPath");
			const passphrase = normOpt(input.passphrase);
			const encrypted = passphrase !== null;
			const exportedAtMs = nowMs();
			const payloadSha256 = sha256Hex(`backup-payload:${destPath}:${exportedAtMs}:${blobs.size}`);
			const archiveSha256 = sha256Hex(`backup-archive:${payloadSha256}:${encrypted ? "enc" : "plain"}`);

			const exportResult: BackupExportResultV1_Serialize = {
				path: destPath,
				archiveSha256,
				byteLen: String(4096 + blobs.size * 128),
				encrypted,
				schemaVersion: phase6Fixtures.backupExportResult.schemaVersion,
				peopleCount: phase6Fixtures.backupExportResult.peopleCount,
				storiesCount: phase6Fixtures.backupExportResult.storiesCount,
				eventsCount: phase6Fixtures.backupExportResult.eventsCount,
				libraryItemsCount: phase6Fixtures.backupExportResult.libraryItemsCount,
				memoryItemsCount: phase6Fixtures.backupExportResult.memoryItemsCount,
				blobsCount: blobs.size,
				blobsLost: 0,
				usedPercent: 1,
				exportedAtMs,
			};

			const manifest: BackupManifestV1_Serialize = {
				formatVersion: 1,
				schemaVersion: exportResult.schemaVersion,
				databaseId: bridge.snapshot.databaseId,
				deviceId: status.deviceId,
				encrypted,
				keyFingerprint: passphrase ? deriveKeyFingerprint(passphrase) : null,
				payloadSha256,
				peopleCount: exportResult.peopleCount,
				storiesCount: exportResult.storiesCount,
				eventsCount: exportResult.eventsCount,
				libraryItemsCount: exportResult.libraryItemsCount,
				memoryItemsCount: exportResult.memoryItemsCount,
				blobsCount: exportResult.blobsCount,
				exportedAtMs,
				valid: true,
			};

			backups.set(destPath, {
				encrypted,
				passphraseHash: passphrase ? sha256Hex(`sc-backup-secret:${passphrase}`) : null,
				exportResult,
				manifest,
			});

			return structuredClone(exportResult);
		},

		backupInspectV1: async input => {
			requireStoryReady();
			const sourcePath = requireText(input.sourcePath, "sourcePath");
			const archive = backups.get(sourcePath);
			if (!archive) {
				throw {
					code: "BACKUP_NOT_FOUND",
					message: `Backup archive not found: ${sourcePath}`,
					retryable: false,
				} satisfies IpcErrorV1;
			}
			verifyArchivePassphrase(archive, input.passphrase);
			return structuredClone(archive.manifest);
		},

		backupRestoreV1: async input => {
			requireStoryReady();
			const sourcePath = requireText(input.sourcePath, "sourcePath");
			if (!RESTORE_MODES.has(input.mode)) {
				validationError(`Unsupported restore mode "${String(input.mode)}"`);
			}
			if (input.mode === "replace" && input.confirmReplace !== true) {
				validationError("confirmReplace must be true when mode is replace");
			}
			if (
				input.mode === "replace" &&
				bridge.snapshot.tasks.some(
					t => t.taskType === "sync_run_v1" && (t.status === "pending" || t.status === "running"),
				)
			) {
				throw structuredClone(phase6Fixtures.errors.restoreBlockedActiveTasks);
			}
			const archive = backups.get(sourcePath);
			if (!archive) {
				throw {
					code: "BACKUP_NOT_FOUND",
					message: `Backup archive not found: ${sourcePath}`,
					retryable: false,
				} satisfies IpcErrorV1;
			}
			verifyArchivePassphrase(archive, input.passphrase);
			const restoredAtMs = nowMs();
			return {
				mode: input.mode,
				preRestoreBackupPath: `C:/AppData/backups/story-pre-restore-${restoredAtMs}.db`,
				peopleRestored: archive.manifest.peopleCount,
				storiesRestored: archive.manifest.storiesCount,
				eventsRestored: archive.manifest.eventsCount,
				libraryItemsRestored: archive.manifest.libraryItemsCount,
				memoryItemsRestored: archive.manifest.memoryItemsCount,
				blobsRestored: archive.manifest.blobsCount,
				autoForksCreated: 0,
				restoredAtMs,
			};
		},
	};
}
