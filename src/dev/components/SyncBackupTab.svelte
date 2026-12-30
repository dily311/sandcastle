<script lang="ts">
	import type {
		BackupRestoreModeV1,
		SyncConflictActionV1,
		SyncRunModeV1,
		SyncTargetKindV1,
	} from "$/lib/bindings";
	import { phase6Fixtures } from "$/lib/ipc/mockTransport";
	import type { Phase6Store } from "$/dev/phase6Store.svelte";

	let {
		phase6,
		disabled = false,
	}: {
		phase6: Phase6Store;
		disabled?: boolean;
	} = $props();

	// Sync config form
	let targetKind = $state<SyncTargetKindV1>(phase6Fixtures.configureInput.targetKind);
	let folderPath = $state(phase6Fixtures.configureInput.folderPath ?? "");
	let driveClientId = $state(phase6Fixtures.configureInput.driveClientId ?? "");
	let driveAccountHint = $state(phase6Fixtures.configureInput.driveAccountHint ?? "");
	let passphrase = $state("");
	let driveTokenJson = $state("");
	let clearPassphrase = $state(false);
	let clearDriveToken = $state(false);

	// Sync run controls
	let syncMode = $state<SyncRunModeV1>(phase6Fixtures.startInput.mode);
	let syncRequestId = $state("");
	let allowInitializeRemote = $state(Boolean(phase6Fixtures.startInput.allowInitializeRemote));

	// Conflict filters
	let conflictStoryId = $state("");
	let unresolvedOnly = $state(true);

	// Blob round-trip
	let blobMimeType = $state("text/plain");
	let blobInputMode = $state<"text" | "base64">("text");
	let blobPayload = $state("Hello E2EE blob round-trip!");
	let blobLookupSha = $state(phase6Fixtures.blobRecord.sha256);

	// Backup / Inspect / Restore
	let backupPath = $state(phase6Fixtures.backupExportInput.destPath);
	let backupPassphrase = $state("");
	let restoreMode = $state<BackupRestoreModeV1>("merge");
	let confirmReplace = $state(false);

	let status = $derived(phase6.status);
	let canRestore = $derived(restoreMode === "merge" || confirmReplace);

	function encodeUtf8Base64(text: string): string {
		const bytes = new TextEncoder().encode(text);
		let binary = "";
		for (const byte of bytes) binary += String.fromCharCode(byte);
		return btoa(binary);
	}

	function decodeBase64Preview(b64: string, mimeType: string): string {
		if (!mimeType.startsWith("text/") && !mimeType.includes("json")) {
			return `${b64.slice(0, 64)}${b64.length > 64 ? "…" : ""}`;
		}
		try {
			const binary = atob(b64);
			const bytes = new Uint8Array(binary.length);
			for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
			return new TextDecoder().decode(bytes);
		} catch {
			return b64;
		}
	}

	async function handleRefreshAll() {
		await Promise.all([
			phase6.refreshStatus(),
			phase6.listConflicts({ storyId: conflictStoryId || null, unresolvedOnly }),
		]);
	}

	async function handleConfigure(e: SubmitEvent) {
		e.preventDefault();
		const saved = await phase6.configureSync({
			targetKind,
			folderPath: targetKind === "folder" ? folderPath : null,
			driveClientId: targetKind === "google_drive" ? driveClientId : null,
			driveAccountHint: targetKind === "google_drive" ? driveAccountHint : null,
			passphrase: clearPassphrase ? null : passphrase || null,
			driveTokenJson: clearDriveToken ? null : driveTokenJson || null,
			clearPassphrase,
			clearDriveToken,
		});
		if (saved) {
			passphrase = "";
			driveTokenJson = "";
			clearPassphrase = false;
			clearDriveToken = false;
		}
	}

	async function handleStartSync() {
		const requestId = syncRequestId.trim() || `sync-${crypto.randomUUID()}`;
		await phase6.startSync({
			requestId,
			mode: syncMode,
			allowInitializeRemote,
		});
	}

	async function handleListConflicts() {
		await phase6.listConflicts({
			storyId: conflictStoryId || null,
			unresolvedOnly,
		});
	}

	async function handleResolve(conflictId: string, action: SyncConflictActionV1) {
		await phase6.resolveConflict(conflictId, action);
	}

	async function handlePutBlob(e: SubmitEvent) {
		e.preventDefault();
		const dataB64 = blobInputMode === "text" ? encodeUtf8Base64(blobPayload) : blobPayload.trim();
		const record = await phase6.putBlob({
			mimeType: blobMimeType,
			dataB64,
		});
		if (record) {
			blobLookupSha = record.sha256;
		}
	}

	async function handleGetBlob() {
		await phase6.getBlob({ sha256: blobLookupSha });
	}

	async function handleExportBackup() {
		await phase6.exportBackup({
			destPath: backupPath,
			passphrase: backupPassphrase || null,
		});
	}

	async function handleInspectBackup() {
		await phase6.inspectBackup({
			sourcePath: backupPath,
			passphrase: backupPassphrase || null,
		});
	}

	async function handleRestoreBackup() {
		await phase6.restoreBackup({
			sourcePath: backupPath,
			passphrase: backupPassphrase || null,
			mode: restoreMode,
			confirmReplace: restoreMode === "replace" ? confirmReplace : false,
		});
	}
</script>

<div class="tab-grid">
	<section aria-label="Sync Status Summary">
		<header>
			<h2>Sync Status <small>Phase 6 · E2EE Two-Device Sync, Blobs &amp; Unified Backup</small></h2>
			<button type="button" disabled={disabled || phase6.syncBusy} onclick={handleRefreshAll}>Refresh Status</button>
		</header>
		{#if phase6.syncError}<p role="alert" class="error">{phase6.syncError}</p>{/if}
		{#if phase6.syncNotice}<p role="status">{phase6.syncNotice}</p>{/if}
		{#if status}
			<dl class="status-grid">
				<dt>deviceId</dt><dd><code>{status.deviceId}</code></dd>
				<dt>targetKind</dt><dd><span class="badge" data-state={status.targetKind}>{status.targetKind}</span></dd>
				<dt>hasPassphrase</dt><dd><span class="badge" data-state={status.hasPassphrase ? "ok" : "none"}>{String(status.hasPassphrase)}</span></dd>
				<dt>hasDriveToken</dt><dd><span class="badge" data-state={status.hasDriveToken ? "ok" : "none"}>{String(status.hasDriveToken)}</span></dd>
				<dt>keyFingerprint</dt><dd><code>{status.keyFingerprint ?? "—"}</code></dd>
				<dt>lastSyncStatus</dt><dd><span class="badge" data-state={status.lastSyncStatus}>{status.lastSyncStatus}</span></dd>
				<dt>localBlobCount</dt><dd>{status.localBlobCount}</dd>
				<dt>unresolvedConflictCount</dt><dd>{status.unresolvedConflictCount}</dd>
				<dt>folderPath</dt><dd><code>{status.folderPath ?? "—"}</code></dd>
				<dt>driveClientId / hint</dt><dd><code>{status.driveClientId ?? "—"}</code> · {status.driveAccountHint ?? "—"}</dd>
				<dt>lastSyncAtMs</dt><dd>{status.lastSyncAtMs ?? "—"}</dd>
				<dt>lastSyncError</dt><dd>{status.lastSyncError ?? "—"}</dd>
			</dl>
		{:else}
			<small>No sync status loaded yet.</small>
		{/if}
	</section>

	<div class="two-col">
		<section aria-label="Sync Configuration">
			<header>
				<h2>Sync Configuration <small>Secrets stored only as flags/fingerprint</small></h2>
			</header>
			<form class="stack" onsubmit={handleConfigure}>
				<div class="row">
					<label class="field compact">
						Target kind
						<select aria-label="Sync target kind" bind:value={targetKind} {disabled}>
							<option value="none">none</option>
							<option value="folder">folder</option>
							<option value="google_drive">google_drive</option>
						</select>
					</label>
					{#if targetKind === "folder"}
						<label class="field">
							Folder path
							<input aria-label="Sync folder path" bind:value={folderPath} placeholder="C:/SandcastleSync" {disabled} />
						</label>
					{:else if targetKind === "google_drive"}
						<label class="field">
							Drive client ID
							<input aria-label="Drive client ID" bind:value={driveClientId} placeholder="client-id.apps.googleusercontent.com" {disabled} />
						</label>
						<label class="field">
							Drive account hint
							<input aria-label="Drive account hint" bind:value={driveAccountHint} placeholder="user@example.com" {disabled} />
						</label>
					{/if}
				</div>
				<div class="row">
					<label class="field">
						E2EE Passphrase
						<input
							aria-label="Sync passphrase"
							type="password"
							autocomplete="off"
							bind:value={passphrase}
							placeholder="Leave blank to keep existing"
							disabled={disabled || clearPassphrase}
						/>
					</label>
					<label class="check">
						<input type="checkbox" bind:checked={clearPassphrase} {disabled} />
						Clear passphrase
					</label>
				</div>
				<div class="row">
					<label class="field">
						Drive OAuth token JSON
						<input
							aria-label="Drive OAuth token JSON"
							type="password"
							autocomplete="off"
							bind:value={driveTokenJson}
							placeholder="Paste OAuth JSON (kept secret)"
							disabled={disabled || clearDriveToken}
						/>
					</label>
					<label class="check">
						<input type="checkbox" bind:checked={clearDriveToken} {disabled} />
						Clear Drive token
					</label>
				</div>
				<div class="row">
					<button type="submit" disabled={disabled || phase6.syncBusy}>Save Sync Config</button>
				</div>
			</form>
		</section>

		<section aria-label="Sync Run">
			<header>
				<h2>Sync Run <small>sync_run_v1 background task</small></h2>
			</header>
			<div class="stack">
				<div class="row">
					<label class="field compact">
						Mode
						<select aria-label="Sync run mode" bind:value={syncMode} {disabled}>
							<option value="full">full</option>
							<option value="push_only">push_only</option>
							<option value="pull_only">pull_only</option>
						</select>
					</label>
					<label class="field">
						Request ID (optional)
						<input aria-label="Sync request ID" bind:value={syncRequestId} placeholder="auto UUID" {disabled} />
					</label>
				</div>
				<div class="row">
					<label class="check">
						<input type="checkbox" bind:checked={allowInitializeRemote} {disabled} />
						allowInitializeRemote
					</label>
					<button type="button" disabled={disabled || phase6.syncBusy} onclick={handleStartSync}>Start Sync</button>
				</div>
				{#if phase6.lastSyncOutcome}
					<div class="preview-box" aria-label="Last sync outcome">
						<div><strong>{phase6.lastSyncOutcome.syncRunId}</strong> · {phase6.lastSyncOutcome.mode} · {phase6.lastSyncOutcome.targetKind}</div>
						<div>bundlesApplied={phase6.lastSyncOutcome.bundlesApplied} · eventsMerged={phase6.lastSyncOutcome.eventsMerged} · idempotentSkips={phase6.lastSyncOutcome.idempotentSkips}</div>
						<div>blobsUploaded={phase6.lastSyncOutcome.blobsUploaded} · blobsDownloaded={phase6.lastSyncOutcome.blobsDownloaded}</div>
						<div>autoForks={phase6.lastSyncOutcome.autoForksCreated} · editConflicts={phase6.lastSyncOutcome.editConflictsRecorded}</div>
						<div>pushedSha=<code>{phase6.lastSyncOutcome.pushedBundleSha256 ? phase6.lastSyncOutcome.pushedBundleSha256.slice(0, 16) + "…" : "null"}</code></div>
					</div>
				{:else if phase6.lastSyncTask}
					<small>Last task: <code>{phase6.lastSyncTask.id}</code> ({phase6.lastSyncTask.status})</small>
				{/if}
			</div>
		</section>
	</div>

	<section aria-label="Conflict Review">
		<header>
			<h2>Conflict Review <small>{phase6.conflicts.length} shown</small></h2>
			<div class="row">
				<input aria-label="Conflict story filter" bind:value={conflictStoryId} placeholder="storyId (all)" {disabled} />
				<label class="check">
					<input type="checkbox" bind:checked={unresolvedOnly} onchange={handleListConflicts} {disabled} />
					unresolvedOnly
				</label>
				<button type="button" disabled={disabled || phase6.conflictsBusy} onclick={handleListConflicts}>Refresh Conflicts</button>
			</div>
		</header>
		{#if phase6.conflictsError}<p role="alert" class="error">{phase6.conflictsError}</p>{/if}
		{#if phase6.conflictsNotice}<p role="status">{phase6.conflictsNotice}</p>{/if}
		<ul class="compact-list">
			{#each phase6.conflicts as conflict (conflict.id)}
				<li>
					<div class="item-meta">
						<span class="badge" data-state={conflict.resolved ? "ok" : "warn"}>{conflict.resolved ? "resolved" : "open"}</span>
						<code>{conflict.id}</code>
						<small>{conflict.kind} · story={conflict.storyId}{conflict.forkStoryId ? ` · fork=${conflict.forkStoryId}` : ""}</small>
						<small>remote={conflict.remoteDeviceId}</small>
					</div>
					{#if !conflict.resolved}
						<div class="row">
							<button type="button" disabled={disabled || phase6.conflictsBusy} onclick={() => handleResolve(conflict.id, "mark_resolved")}>Mark Resolved</button>
							<button type="button" disabled={disabled || phase6.conflictsBusy} onclick={() => handleResolve(conflict.id, "keep_original_soft_delete_fork")}>Keep Original</button>
							<button type="button" disabled={disabled || phase6.conflictsBusy} onclick={() => handleResolve(conflict.id, "keep_fork_soft_delete_original")}>Keep Fork</button>
						</div>
					{:else}
						<small>resolvedAt={conflict.resolvedAt ?? "—"}</small>
					{/if}
				</li>
			{:else}
				<li><small>No conflicts matching filter.</small></li>
			{/each}
		</ul>
	</section>

	<div class="two-col">
		<section aria-label="Blob Round-Trip">
			<header>
				<h2>Blob Store Round-Trip <small>Content-addressed SHA-256</small></h2>
			</header>
			{#if phase6.blobError}<p role="alert" class="error">{phase6.blobError}</p>{/if}
			{#if phase6.blobNotice}<p role="status">{phase6.blobNotice}</p>{/if}
			<form class="stack" onsubmit={handlePutBlob}>
				<div class="row">
					<label class="field compact">
						MIME type
						<input aria-label="Blob MIME type" bind:value={blobMimeType} placeholder="text/plain" {disabled} />
					</label>
					<label class="field compact">
						Encoding
						<select aria-label="Blob payload encoding" bind:value={blobInputMode} {disabled}>
							<option value="text">UTF-8 text</option>
							<option value="base64">Base64</option>
						</select>
					</label>
				</div>
				<label class="field">
					Payload
					<input aria-label="Blob payload" bind:value={blobPayload} placeholder="Content to store" {disabled} />
				</label>
				<div class="row">
					<button type="submit" disabled={disabled || phase6.blobBusy}>Put Blob</button>
				</div>
			</form>
			<div class="divider"></div>
			<div class="row">
				<label class="field">
					SHA-256 lookup
					<input aria-label="Blob SHA-256" bind:value={blobLookupSha} placeholder="64-hex sha256" {disabled} />
				</label>
				<button type="button" disabled={disabled || phase6.blobBusy} onclick={handleGetBlob}>Get Blob</button>
			</div>
			{#if phase6.lastBlobRecord}
				<div class="preview-box" aria-label="Last stored blob record">
					<div>PUT: <code>{phase6.lastBlobRecord.sha256}</code></div>
					<div>{phase6.lastBlobRecord.mimeType} · {phase6.lastBlobRecord.byteLen} bytes</div>
				</div>
			{/if}
			{#if phase6.lastBlobData}
				<div class="preview-box" aria-label="Retrieved blob data">
					<div>GET: <code>{phase6.lastBlobData.sha256}</code></div>
					<div>{phase6.lastBlobData.mimeType} · {phase6.lastBlobData.byteLen} bytes</div>
					<div>Preview: {decodeBase64Preview(phase6.lastBlobData.dataB64, phase6.lastBlobData.mimeType)}</div>
				</div>
			{/if}
		</section>

		<section aria-label="Unified Backup and Restore">
			<header>
				<h2>Unified Backup / Inspect / Restore</h2>
			</header>
			{#if phase6.backupError}<p role="alert" class="error">{phase6.backupError}</p>{/if}
			{#if phase6.backupNotice}<p role="status">{phase6.backupNotice}</p>{/if}
			<div class="stack">
				<label class="field">
					Archive path
					<input aria-label="Backup archive path" bind:value={backupPath} placeholder="C:/SandcastleBackups/snap-001.scbackup" {disabled} />
				</label>
				<label class="field">
					Backup passphrase (optional)
					<input
						aria-label="Backup passphrase"
						type="password"
						autocomplete="off"
						bind:value={backupPassphrase}
						placeholder="Required if encrypted"
						{disabled}
					/>
				</label>
				<div class="row">
					<button type="button" disabled={disabled || phase6.backupBusy} onclick={handleExportBackup}>Export Backup</button>
					<button type="button" disabled={disabled || phase6.backupBusy} onclick={handleInspectBackup}>Inspect Backup</button>
				</div>
				<div class="divider"></div>
				<div class="row">
					<label class="field compact">
						Restore mode
						<select aria-label="Backup restore mode" bind:value={restoreMode} {disabled}>
							<option value="merge">merge</option>
							<option value="replace">replace</option>
						</select>
					</label>
					{#if restoreMode === "replace"}
						<label class="check warn">
							<input type="checkbox" bind:checked={confirmReplace} {disabled} />
							Confirm replace database
						</label>
					{/if}
					<button type="button" disabled={disabled || phase6.backupBusy || !canRestore} onclick={handleRestoreBackup}>Restore Backup</button>
				</div>
				{#if phase6.lastManifest}
					<div class="preview-box" aria-label="Backup manifest">
						<div>format=v{phase6.lastManifest.formatVersion} · schema=v{phase6.lastManifest.schemaVersion} · valid={String(phase6.lastManifest.valid)}</div>
						<div>encrypted={String(phase6.lastManifest.encrypted)} · keyFp=<code>{phase6.lastManifest.keyFingerprint ?? "null"}</code></div>
						<div>people={phase6.lastManifest.peopleCount} · stories={phase6.lastManifest.storiesCount} · events={phase6.lastManifest.eventsCount} · lib={phase6.lastManifest.libraryItemsCount} · mem={phase6.lastManifest.memoryItemsCount} · blobs={phase6.lastManifest.blobsCount}</div>
					</div>
				{/if}
				{#if phase6.lastRestoreResult}
					<div class="preview-box" aria-label="Last restore result">
						<div>mode={phase6.lastRestoreResult.mode} · eventsRestored={phase6.lastRestoreResult.eventsRestored} · blobsRestored={phase6.lastRestoreResult.blobsRestored}</div>
						<div>preRestoreBackupPath=<code>{phase6.lastRestoreResult.preRestoreBackupPath}</code></div>
					</div>
				{/if}
			</div>
		</section>
	</div>
</div>

<style>
	.tab-grid { display: grid; gap: 12px; min-width: 0; }
	.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; min-width: 0; }
	.stack { display: grid; gap: 8px; }
	section { min-width: 0; padding: 14px; background: #191c24; border: 1px solid #303542; border-radius: 9px; }
	header, .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
	header { justify-content: space-between; margin-bottom: 10px; }
	h2 { margin: 0; font-size: 15px; }
	h2 small { margin-left: 6px; font-weight: 400; color: #a4afc4; }
	small, dt { font-size: 12px; color: #a4afc4; }
	.status-grid { display: grid; grid-template-columns: repeat(4, minmax(0, auto) minmax(0, 1fr)); gap: 5px 12px; margin: 0; }
	dd { margin: 0; min-width: 0; overflow-wrap: anywhere; font: 12px/1.5 ui-monospace, Consolas, monospace; }
	.field { display: grid; gap: 3px; flex: 1; min-width: 140px; font-size: 12px; color: #a4afc4; }
	.field.compact { flex: 0 1 160px; min-width: 120px; }
	.check { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: #a4afc4; }
	.warn { color: #f6c474; }
	input:not([type="checkbox"]), select, button {
		background: #242a37; border: 1px solid #3b465a; border-radius: 5px; color: inherit; font: inherit; padding: 5px 8px;
	}
	input:not([type="checkbox"]), select { background: #12151d; min-width: 0; }
	button:enabled { cursor: pointer; }
	button:enabled:hover { border-color: #91c1ff; background: #2c3a50; }
	button:disabled, input:disabled { opacity: 0.5; }
	.compact-list { list-style: none; padding: 8px; margin: 6px 0 0; background: #12151d; border-radius: 6px; display: grid; gap: 7px; max-height: 240px; overflow: auto; }
	.compact-list li { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; flex-wrap: wrap; }
	.item-meta { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; flex: 1; min-width: 180px; }
	.badge { display: inline-block; padding: 2px 7px; border-radius: 5px; background: #2a303c; color: #a4afc4; font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
	.badge[data-state="ok"], .badge[data-state="folder"], .badge[data-state="google_drive"] { color: #70e0b5; background: #183630; }
	.badge[data-state="warn"] { color: #f6c474; background: #3b3018; }
	.divider { border-top: 1px solid #303542; margin: 10px 0; }
	.preview-box { margin: 8px 0 0; padding: 8px; background: #12151d; border: 1px solid #303542; border-radius: 6px; font: 12px/1.5 ui-monospace, Consolas, monospace; display: grid; gap: 4px; overflow-wrap: anywhere; }
	.error { color: #ff9c9c; margin: 4px 0; }
	p[role="status"] { color: #91c1ff; margin: 4px 0; }
	@media (max-width: 900px) {
		.two-col { grid-template-columns: 1fr; }
		.status-grid { grid-template-columns: auto 1fr; }
	}
</style>
