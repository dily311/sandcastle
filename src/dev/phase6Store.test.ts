import { describe, expect, it } from "vitest";
import { createMockTransport, fixtures, phase1Fixtures, phase6Fixtures } from "$/lib/ipc/mockTransport";
import { createPhase6Store, parseSyncRunOutcome } from "./phase6Store.svelte";

describe("Phase 6 store & fixture-backed mock", () => {
	it("loads status, configures folder/google_drive targets, and never exposes raw secrets", async () => {
		const transport = createMockTransport();
		const phase6 = createPhase6Store(transport);

		const initial = await phase6.refreshStatus();
		expect(initial?.deviceId).toBe(phase6Fixtures.syncStatus.deviceId);
		expect(initial?.targetKind).toBe("folder");
		expect(initial?.hasPassphrase).toBe(true);
		expect(initial?.hasDriveToken).toBe(false);
		expect(initial?.localBlobCount).toBe(2);
		expect(initial?.unresolvedConflictCount).toBe(1);

		const secretPassphrase = "super-secret-e2ee-passphrase-xyz";
		const secretOauth = '{"refresh_token":"1//secret-refresh-token"}';

		const configured = await phase6.configureSync({
			targetKind: "google_drive",
			folderPath: null,
			driveClientId: "client-123.apps.googleusercontent.com",
			driveAccountHint: "alice@example.com",
			passphrase: secretPassphrase,
			driveTokenJson: secretOauth,
			clearPassphrase: false,
			clearDriveToken: false,
		});

		expect(configured).not.toBeNull();
		expect(configured?.targetKind).toBe("google_drive");
		expect(configured?.folderPath).toBe(phase6Fixtures.syncStatus.folderPath);
		expect(configured?.driveClientId).toBe("client-123.apps.googleusercontent.com");
		expect(configured?.driveAccountHint).toBe("alice@example.com");
		expect(configured?.hasPassphrase).toBe(true);
		expect(configured?.hasDriveToken).toBe(true);
		expect(configured?.keyFingerprint).toMatch(/^[0-9a-f]{16}$/);
		expect(configured?.keyFingerprint).not.toBe(phase6Fixtures.syncStatus.keyFingerprint);

		const serialized = JSON.stringify(configured);
		expect(serialized).not.toContain(secretPassphrase);
		expect(serialized).not.toContain("secret-refresh-token");
		expect(phase6.syncNotice).not.toContain(secretPassphrase);
		expect(phase6.syncNotice).not.toContain("secret-refresh-token");

		// Clearing secrets updates flags cleanly
		const cleared = await phase6.configureSync({
			targetKind: "none",
			folderPath: null,
			driveClientId: null,
			driveAccountHint: null,
			passphrase: null,
			driveTokenJson: null,
			clearPassphrase: true,
			clearDriveToken: true,
		});
		expect(cleared?.targetKind).toBe("none");
		expect(cleared?.hasPassphrase).toBe(false);
		expect(cleared?.hasDriveToken).toBe(false);
		expect(cleared?.keyFingerprint).toBeNull();
	});

	it("enforces SYNC_NOT_CONFIGURED, SYNC_REMOTE_NOT_INITIALIZED, and runs async sync_run_v1 tasks", async () => {
		const transport = createMockTransport();
		const phase6 = createPhase6Store(transport);
		await phase6.start();

		try {
			// Clear config -> SYNC_NOT_CONFIGURED
			await phase6.configureSync({
				targetKind: "none",
				folderPath: null,
				driveClientId: null,
				driveAccountHint: null,
				passphrase: null,
				driveTokenJson: null,
				clearPassphrase: true,
				clearDriveToken: true,
			});
			const unconfigured = await phase6.startSync({
				requestId: "sync-req-unconf",
				mode: "full",
				allowInitializeRemote: true,
			});
			expect(unconfigured).toBeNull();
			expect(phase6.syncError).toContain(phase6Fixtures.errors.syncNotConfigured.code);

			// Configure brand new folder -> uninitialized remote requires allowInitializeRemote=true
			await phase6.configureSync({
				targetKind: "folder",
				folderPath: "C:/NewSyncFolder",
				driveClientId: null,
				driveAccountHint: null,
				passphrase: "fresh-sync-passphrase",
				driveTokenJson: null,
				clearPassphrase: false,
				clearDriveToken: false,
			});
			const blockedInit = await phase6.startSync({
				requestId: "sync-req-noinit",
				mode: "full",
				allowInitializeRemote: false,
			});
			expect(blockedInit).toBeNull();
			expect(phase6.syncError).toContain(phase6Fixtures.errors.syncRemoteNotInitialized.code);

			// Allow initialize -> async sync_run_v1 task completes with serialized outcome
			const task = await phase6.startSync({
				requestId: "sync-req-init-ok",
				mode: "full",
				allowInitializeRemote: true,
			});
			expect(task).not.toBeNull();
			expect(task?.taskType).toBe("sync_run_v1");
			expect(task?.scopeKey).toBe("sync:global");

			const done = await phase6.waitForTaskCompletion(task!.id);
			expect(done?.status).toBe("completed");
			const outcome = parseSyncRunOutcome(done?.resultText);
			expect(outcome).not.toBeNull();
			expect(outcome?.mode).toBe("full");
			expect(outcome?.targetKind).toBe("folder");
			expect(outcome?.pushedBundleSha256).toMatch(/^[0-9a-f]{64}$/);
			expect(outcome?.eventsMerged).toBeGreaterThanOrEqual(1);

			// Idempotent replay with same requestId returns existing task
			const replay = await phase6.startSync({
				requestId: "sync-req-init-ok",
				mode: "full",
				allowInitializeRemote: true,
			});
			expect(replay?.id).toBe(task?.id);

			// pull_only returns null pushedBundleSha256
			const pullTask = await phase6.startSync({
				requestId: "sync-req-pull",
				mode: "pull_only",
				allowInitializeRemote: false,
			});
			const pullDone = await phase6.waitForTaskCompletion(pullTask!.id);
			const pullOutcome = parseSyncRunOutcome(pullDone?.resultText);
			expect(pullOutcome?.mode).toBe("pull_only");
			expect(pullOutcome?.pushedBundleSha256).toBeNull();

			// Changing passphrase against initialized remote triggers SYNC_PASSPHRASE_MISMATCH
			await phase6.configureSync({
				targetKind: "folder",
				folderPath: "C:/NewSyncFolder",
				driveClientId: null,
				driveAccountHint: null,
				passphrase: "wrong-passphrase-for-remote",
				driveTokenJson: null,
				clearPassphrase: false,
				clearDriveToken: false,
			});
			const mismatch = await phase6.startSync({
				requestId: "sync-req-mismatch",
				mode: "full",
				allowInitializeRemote: false,
			});
			expect(mismatch).toBeNull();
			expect(phase6.syncError).toContain(phase6Fixtures.errors.syncPassphraseMismatch.code);
		} finally {
			phase6.destroy();
		}
	});

	it("lists, filters, and resolves sync conflicts, and throws SYNC_CONFLICT_NOT_FOUND for unknown IDs", async () => {
		const transport = createMockTransport();
		const phase6 = createPhase6Store(transport);

		const open = await phase6.listConflicts({ storyId: "story-root", unresolvedOnly: true });
		expect(open).toHaveLength(1);
		expect(open[0].id).toBe("conflict-001");

		const emptyFilter = await phase6.listConflicts({ storyId: "story-other", unresolvedOnly: true });
		expect(emptyFilter).toHaveLength(0);

		const missing = await phase6.resolveConflict("conflict-missing", "mark_resolved");
		expect(missing).toBeNull();
		expect(phase6.conflictsError).toContain(phase6Fixtures.errors.syncConflictNotFound.code);

		const resolved = await phase6.resolveConflict("conflict-001", "keep_original_soft_delete_fork");
		expect(resolved?.resolved).toBe(true);
		expect(resolved?.resolvedAt).not.toBeNull();
		expect(phase6.status?.unresolvedConflictCount).toBe(0);

		const stillOpen = await phase6.listConflicts({ storyId: "story-root", unresolvedOnly: true });
		expect(stillOpen).toHaveLength(0);

		const allRows = await phase6.listConflicts({ storyId: "story-root", unresolvedOnly: false });
		expect(allRows).toHaveLength(1);
		expect(allRows[0].resolved).toBe(true);
	});

	it("round-trips content-addressed blobs and handles BLOB_NOT_FOUND", async () => {
		const transport = createMockTransport();
		const phase6 = createPhase6Store(transport);

		const before = await phase6.refreshStatus();
		expect(before?.localBlobCount).toBe(2);

		const payloadB64 = btoa("sandcastle-phase6-test-blob");
		const put = await phase6.putBlob({
			mimeType: "text/plain",
			dataB64: payloadB64,
		});
		expect(put).not.toBeNull();
		expect(put?.sha256).toMatch(/^[0-9a-f]{64}$/);
		expect(put?.byteLen).toBe("sandcastle-phase6-test-blob".length);
		expect(phase6.status?.localBlobCount).toBe(3);

		// Deduplicated put does not double-count
		const putDup = await phase6.putBlob({
			mimeType: "text/plain",
			dataB64: payloadB64,
		});
		expect(putDup?.sha256).toBe(put?.sha256);
		expect(phase6.status?.localBlobCount).toBe(3);

		const got = await phase6.getBlob({ sha256: put!.sha256 });
		expect(got?.dataB64).toBe(payloadB64);
		expect(got?.mimeType).toBe("text/plain");
		expect(got?.byteLen).toBe(put?.byteLen);

		const missing = await phase6.getBlob({ sha256: "0".repeat(64) });
		expect(missing).toBeNull();
		expect(phase6.blobError).toContain(phase6Fixtures.errors.blobNotFound.code);
	});

	it("handles backup export/inspect/restore, BACKUP_PASSPHRASE_REQUIRED, and replace confirm guard", async () => {
		const transport = createMockTransport();
		const phase6 = createPhase6Store(transport);

		const exported = await phase6.exportBackup({
			destPath: "C:/Backups/test-01.scbackup",
			passphrase: "backup-secret-password",
		});
		expect(exported).not.toBeNull();
		expect(exported?.encrypted).toBe(true);
		expect(exported?.archiveSha256).toMatch(/^[0-9a-f]{64}$/);

		// Missing passphrase -> BACKUP_PASSPHRASE_REQUIRED
		const noPass = await phase6.inspectBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: null,
		});
		expect(noPass).toBeNull();
		expect(phase6.backupError).toContain(phase6Fixtures.errors.backupPassphraseRequired.code);

		// Wrong passphrase -> BACKUP_PASSPHRASE_REQUIRED
		const wrongPass = await phase6.inspectBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: "wrong-password",
		});
		expect(wrongPass).toBeNull();
		expect(phase6.backupError).toContain(phase6Fixtures.errors.backupPassphraseRequired.code);

		// Valid passphrase -> manifest returned
		const manifest = await phase6.inspectBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: "backup-secret-password",
		});
		expect(manifest?.valid).toBe(true);
		expect(manifest?.encrypted).toBe(true);
		expect(manifest?.keyFingerprint).toMatch(/^[0-9a-f]{16}$/);

		// Replace mode without confirmReplace -> VALIDATION_ERROR
		const unconfirmedReplace = await phase6.restoreBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: "backup-secret-password",
			mode: "replace",
			confirmReplace: false,
		});
		expect(unconfirmedReplace).toBeNull();
		expect(phase6.backupError).toContain("VALIDATION_ERROR");

		// Merge mode works without confirmReplace
		const mergeResult = await phase6.restoreBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: "backup-secret-password",
			mode: "merge",
			confirmReplace: false,
		});
		expect(mergeResult?.mode).toBe("merge");
		expect(mergeResult?.preRestoreBackupPath).toContain("pre-restore");

		// Replace mode with confirmReplace=true succeeds
		const replaceResult = await phase6.restoreBackup({
			sourcePath: "C:/Backups/test-01.scbackup",
			passphrase: "backup-secret-password",
			mode: "replace",
			confirmReplace: true,
		});
		expect(replaceResult?.mode).toBe("replace");
		expect(replaceResult?.eventsRestored).toBe(manifest?.eventsCount);
	});

	it.each(["degraded", "initializationFailed"] as const)(
		"surfaces STORY_STORE_UNAVAILABLE in %s mode across Phase 6 commands",
		async phase => {
			const transport = createMockTransport({ health: fixtures.healthStates[phase] });
			const phase6 = createPhase6Store(transport);

			await phase6.refreshStatus();
			expect(phase6.storyUnavailable).toBe(true);
			expect(phase6.syncError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase6.listConflicts({ unresolvedOnly: true });
			expect(phase6.conflictsError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase6.getBlob({ sha256: phase6Fixtures.blobRecord.sha256 });
			expect(phase6.blobError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);

			await phase6.inspectBackup({
				sourcePath: phase6Fixtures.backupExportInput.destPath,
				passphrase: phase6Fixtures.backupExportInput.passphrase,
			});
			expect(phase6.backupError).toContain(phase1Fixtures.errors.storyStoreUnavailable.code);
		},
	);
});
