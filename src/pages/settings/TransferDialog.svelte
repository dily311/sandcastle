<script lang="ts">
	import type {
		BackupRestoreModeV1,
		LinkRemoteHostV1,
		LinkTransferDirectionV1,
		LinkTransferV1_Serialize as LinkTransfer,
		ProviderProfileV1,
	} from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import { formatBytes, isCancellableStage, isTerminalStage, progressPercent } from "./transferFormat";

	const TRANSFER_POLL_MS = 1000;

	let {
		host,
		onclose,
		onupdated,
	}: {
		host: LinkRemoteHostV1;
		onclose: () => void;
		onupdated?: () => Promise<void> | void;
	} = $props();

	const app = useApp();
	const { commands } = app;

	let direction = $state<LinkTransferDirectionV1>("download_to_client");
	let mode = $state<BackupRestoreModeV1>("merge");
	let confirmReplace = $state(false);
	let transferSettings = $state(false);
	let transferSecrets = $state(false);

	let sessionId = $state<string | null>(null);
	let transfer = $state.raw<LinkTransfer | null>(null);
	let busy = $state<string | null>(null);
	let awaitingSecretsApproval = $state(false);

	// Provider profiles for post-restore download or post-upload export
	let profiles = $state.raw<ProviderProfileV1[]>([]);
	let selectedProfileIds = $state<string[]>([]);
	let confirmSecretExport = $state(false);
	let lastCommittedSessionId = $state<string | null>(null);
	/** Sessions whose stories were already restored here before settings and keys came. */
	let restoredSessionIds = $state.raw(new Set<string>());
	let lastFailedSessionId: string | null = null;
	const restoredThenFailed = $derived(transfer?.stage === "failed" && restoredSessionIds.has(transfer.sessionId));

	const directionOptions = $derived<{ value: LinkTransferDirectionV1; label: string }[]>([
		{ value: "download_to_client", label: t("link.transfer.receive") },
		{ value: "upload_to_host", label: t("link.transfer.send") },
	]);
	const modeOptions = $derived<{ value: BackupRestoreModeV1; label: string }[]>([
		{ value: "merge", label: t("link.transfer.modeMerge") },
		{ value: "replace", label: t("link.transfer.modeReplace") },
	]);

	const activeStage = $derived(transfer?.stage ?? null);
	const isActive = $derived(transfer !== null && !isTerminalStage(transfer.stage));
	const canStartDownload = $derived((mode === "merge" || confirmReplace) && busy === null && !isActive);
	const canStartUpload = $derived(busy === null && !isActive);
	const canCancel = $derived(transfer !== null && isCancellableStage(transfer.stage) && busy === null);
	const canRetry = $derived(
		transfer !== null &&
			busy === null &&
			!restoredThenFailed &&
			(transfer.stage === "failed" || (!isTerminalStage(transfer.stage) && Boolean(transfer.error))),
	);
	const percent = $derived(transfer ? progressPercent(transfer.committedOffset, transfer.byteLen) : 0);
	const estimatedSpaceBytes = $derived.by(() => {
		if (!transfer) return 0;
		const len = Number(transfer.byteLen) || 0;
		const db = Number(transfer.hostDbBytes) || 0;
		return len > 0 ? len * 2 + db : 0;
	});
	const selectableProfiles = $derived(
		transfer?.direction === "upload_to_host" ? profiles.filter(p => p.hasSecret) : profiles,
	);
	const stageTone = $derived(
		activeStage === "failed" || activeStage === "cancelled"
			? "danger"
			: activeStage === "committed"
				? "ok"
				: "accent",
	);

	async function loadProfiles() {
		try {
			const list = await commands.providerListProfilesV1();
			profiles = list;
			selectedProfileIds = selectedProfileIds.filter(id => list.some(p => p.id === id));
		} catch {
			// Profiles are optional for post-transfer secret actions.
		}
	}

	async function pollTransfer() {
		try {
			const list = await commands.deviceLinkTransferStatusV1();
			const match = sessionId
				? list.find(item => item.sessionId === sessionId)
				: list.find(item => !item.localHost && item.peerId === host.hostId && !isTerminalStage(item.stage));
			if (match) {
				transfer = match;
				sessionId = match.sessionId;
				direction = match.direction;
				if (match.stage === "finalizing" && !restoredSessionIds.has(match.sessionId)) {
					restoredSessionIds = new Set([...restoredSessionIds, match.sessionId]);
					if (match.direction === "download_to_client") await app.load();
				}
				if (match.stage === "failed" && lastFailedSessionId !== match.sessionId) {
					lastFailedSessionId = match.sessionId;
					if (restoredSessionIds.has(match.sessionId)) {
						if (match.direction === "download_to_client") await app.load();
						showError(t("link.transfer.finalizeFailed"), { code: match.error ?? "LINK_TRANSFER_FAILED" });
					}
				}
				if (match.stage === "committed" && lastCommittedSessionId !== match.sessionId) {
					lastCommittedSessionId = match.sessionId;
					if (match.direction === "download_to_client") {
						await app.load();
						showInfo(t("link.transfer.completedDownload"));
					} else {
						showInfo(t("link.transfer.completedUpload"));
					}
					await loadProfiles();
					await onupdated?.();
				}
			}
		} catch {
			// Ignore transient poll errors; explicit actions surface errors.
		}
	}

	$effect(() => {
		void pollTransfer();
		void loadProfiles();
	});

	$effect(() => {
		if (!sessionId || (transfer && isTerminalStage(transfer.stage))) return;
		const timer = setInterval(() => {
			void pollTransfer();
		}, TRANSFER_POLL_MS);
		return () => clearInterval(timer);
	});

	async function startTransfer() {
		if (busy) return;
		if (direction === "download_to_client" && mode === "replace" && !confirmReplace) {
			showError(t("error.save"), t("error.LINK_CONFIRM_REPLACE"));
			return;
		}
		busy = "start";
		try {
			const nextId =
				direction === "download_to_client"
					? await commands.deviceLinkStartDownloadTransferV1({
							hostId: host.hostId,
							mode,
							confirmReplace: mode === "replace" && confirmReplace,
							transferSettings,
							transferSecrets,
						})
					: await commands.deviceLinkStartUploadTransferV1(host.hostId);
			sessionId = nextId;
			confirmSecretExport = false;
			selectedProfileIds = [];
			await pollTransfer();
			await onupdated?.();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function cancelTransfer() {
		if (!transfer || busy) return;
		busy = "cancel";
		try {
			await commands.deviceLinkCancelTransferV1(transfer.sessionId);
			showInfo(t("link.transfer.cancelledToast"));
			await pollTransfer();
			await onupdated?.();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	function toggleProfile(id: string) {
		selectedProfileIds = selectedProfileIds.includes(id)
			? selectedProfileIds.filter(item => item !== id)
			: [...selectedProfileIds, id];
	}

	async function requestSecretsDownload() {
		if (!transfer || !selectedProfileIds.length || awaitingSecretsApproval) return;
		awaitingSecretsApproval = true;
		try {
			await commands.deviceLinkRequestSecretsDownloadV1(transfer.sessionId, [...selectedProfileIds]);
			showInfo(t("link.transfer.secretsDownloaded"));
			await app.load();
			await loadProfiles();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			awaitingSecretsApproval = false;
		}
	}

	async function uploadSecrets() {
		if (!transfer || !selectedProfileIds.length || !confirmSecretExport || busy) return;
		busy = "uploadSecrets";
		try {
			await commands.deviceLinkUploadSecretsV1(transfer.sessionId, [...selectedProfileIds], true);
			confirmSecretExport = false;
			showInfo(t("link.transfer.secretsUploaded"));
			await onupdated?.();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}
</script>

<Dialog title={t("link.transfer.title", { name: host.hostName })} wide {onclose}>
	{#if host.role === "chat"}
		<p class="notice warn" role="note">{t("link.transfer.chatRoleHint")}</p>
	{/if}

	<div class="block">
		<span class="label">{t("link.transfer.direction")}</span>
		<RadioGroup
			label={t("link.transfer.direction")}
			value={direction}
			options={directionOptions}
			onchange={next => {
				if (!isActive) {
					direction = next;
					confirmReplace = false;
					confirmSecretExport = false;
					selectedProfileIds = [];
				}
			}}
		/>
	</div>

	{#if direction === "download_to_client"}
		<div class="card">
			<div class="block">
				<span class="label">{t("link.transfer.restoreMode")}</span>
				<RadioGroup
					label={t("link.transfer.restoreMode")}
					value={mode}
					options={modeOptions}
					onchange={next => {
						if (!isActive) {
							mode = next;
							confirmReplace = false;
						}
					}}
				/>
			</div>

			{#if mode === "replace"}
				<label class="check warn">
					<input type="checkbox" bind:checked={confirmReplace} disabled={isActive} />
					<span>{t("link.transfer.confirmReplace")}</span>
				</label>
			{/if}

			<div class="toggle-row">
				<div class="text">
					<b>{t("link.transfer.transferSettings")}</b>
					<p>{t("link.transfer.transferSettingsHelp")}</p>
				</div>
				<Switch
					label={t("link.transfer.transferSettings")}
					checked={transferSettings}
					disabled={isActive}
					onchange={checked => (transferSettings = checked)}
				/>
			</div>

			<div class="toggle-row">
				<div class="text">
					<b>{t("link.transfer.transferSecrets")}</b>
					<p>{t("link.transfer.transferSecretsHelp")}</p>
				</div>
				<Switch
					label={t("link.transfer.transferSecrets")}
					checked={transferSecrets}
					disabled={isActive}
					onchange={checked => (transferSecrets = checked)}
				/>
			</div>

			<p class="note">{t("link.transfer.spaceNote")}</p>

			<div class="actions">
				<Button look={mode === "replace" ? "danger" : "primary"} disabled={!canStartDownload} onclick={startTransfer}>
					{t("link.transfer.startReceive")}
				</Button>
			</div>
		</div>
	{:else}
		<div class="card">
			<p class="notice" role="note">{t("link.transfer.uploadNotice")}</p>
			<div class="actions">
				<Button look="primary" disabled={!canStartUpload} onclick={startTransfer}>
					{t("link.transfer.startSend")}
				</Button>
			</div>
		</div>
	{/if}

	{#if transfer}
		<section class="progress-card" aria-label={t("link.transfer.progressTitle")}>
			<div class="progress-head">
				<strong>{t("link.transfer.progressTitle")}</strong>
				<span class="badge" class:danger={stageTone === "danger"} class:ok={stageTone === "ok"}>
					{t(`link.transfer.stage.${transfer.stage}`)}
				</span>
			</div>

			{#if Number(transfer.byteLen) > 0}
				<div class="meter" role="progressbar" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}>
					<div class="fill" style:width={`${percent}%`}></div>
				</div>
				<p class="meta">
					{t("link.transfer.bytesProgress", {
						done: formatBytes(transfer.committedOffset),
						total: formatBytes(transfer.byteLen),
						percent: String(percent),
					})}
				</p>
			{/if}

			{#if transfer.stories || transfer.people || transfer.events || transfer.libraries || transfer.blobs}
				<p class="meta">
					{t("link.transfer.manifest", {
						stories: String(transfer.stories),
						people: String(transfer.people),
						events: String(transfer.events),
						libraries: String(transfer.libraries),
						blobs: String(transfer.blobs),
					})}
				</p>
			{/if}

			{#if estimatedSpaceBytes > 0 && transfer.direction === "download_to_client"}
				<p class="meta">{t("link.transfer.spaceRequired", { size: formatBytes(estimatedSpaceBytes) })}</p>
			{/if}

			{#if transfer.stage === "finalizing"}
				<p class="notice" role="status">{t("link.transfer.finalizingHint")}</p>
			{/if}

			{#if restoredThenFailed}
				<p class="notice warn" role="alert">{t("link.transfer.finalizeFailed")}</p>
			{/if}

			{#if transfer.error}
				<p class="notice warn" role="alert">{explain({ code: transfer.error })}</p>
			{/if}

			{#if canCancel || canRetry}
				<div class="actions">
					{#if canRetry}
						<Button look="primary" onclick={startTransfer}>{t("link.transfer.retryResume")}</Button>
					{/if}
					{#if canCancel}
						<Button look="danger" onclick={cancelTransfer}>{t("link.transfer.cancel")}</Button>
					{/if}
				</div>
			{/if}
		</section>

		{#if transfer.stage === "committed" && transfer.direction === "download_to_client"}
			<section class="card" aria-label={t("link.transfer.secretsDownloadTitle")}>
				<strong>{t("link.transfer.secretsDownloadTitle")}</strong>
				<p>{t("link.transfer.secretsDownloadHelp")}</p>
				{#if selectableProfiles.length}
					<div class="checks">
						{#each selectableProfiles as profile (profile.id)}
							<label class="check">
								<input
									type="checkbox"
									checked={selectedProfileIds.includes(profile.id)}
									disabled={awaitingSecretsApproval}
									onchange={() => toggleProfile(profile.id)}
								/>
								<span>{profile.name} <code>({profile.providerKind})</code></span>
							</label>
						{/each}
					</div>
				{:else}
					<p>{t("link.transfer.noProfiles")}</p>
				{/if}

				{#if awaitingSecretsApproval}
					<p class="notice" role="status">{t("link.transfer.waitingHostApproval")}</p>
				{/if}

				<div class="actions">
					<Button
						look="primary"
						disabled={!selectedProfileIds.length || awaitingSecretsApproval}
						onclick={requestSecretsDownload}
					>
						{awaitingSecretsApproval ? t("link.transfer.waitingHostApproval") : t("link.transfer.secretsDownloadButton")}
					</Button>
				</div>
			</section>
		{:else if transfer.stage === "committed" && transfer.direction === "upload_to_host"}
			<section class="card" aria-label={t("link.transfer.secretsUploadTitle")}>
				<strong>{t("link.transfer.secretsUploadTitle")}</strong>
				<p>{t("link.transfer.secretsUploadHelp")}</p>
				{#if selectableProfiles.length}
					<div class="checks">
						{#each selectableProfiles as profile (profile.id)}
							<label class="check">
								<input
									type="checkbox"
									checked={selectedProfileIds.includes(profile.id)}
									disabled={busy !== null}
									onchange={() => toggleProfile(profile.id)}
								/>
								<span>{profile.name} <code>({profile.providerKind})</code></span>
							</label>
						{/each}
					</div>
					<label class="check warn">
						<input type="checkbox" bind:checked={confirmSecretExport} disabled={busy !== null} />
						<span>{t("link.transfer.confirmSecretExport")}</span>
					</label>
				{:else}
					<p>{t("link.transfer.noSecretProfiles")}</p>
				{/if}

				<div class="actions">
					<Button
						look="danger"
						disabled={!selectedProfileIds.length || !confirmSecretExport || busy !== null}
						onclick={uploadSecrets}
					>
						{t("link.transfer.secretsUploadButton")}
					</Button>
				</div>
			</section>
		{/if}
	{/if}

	<div class="actions">
		<Button onclick={onclose}>{t("common.close")}</Button>
	</div>
</Dialog>

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	b,
	strong {
		color: var(--color-text);
		font: var(--text-body-medium);
	}
	code {
		font: var(--text-code);
	}
	.block {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
	}
	.label {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	.card,
	.progress-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-12);
		border: var(--stroke-thin) solid var(--color-line);
		border-radius: var(--radius-card);
		background-color: var(--color-card);
	}
	.toggle-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
		padding-top: var(--space-8);
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.text {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-2);
	}
	.checks {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
	}
	.check {
		display: flex;
		align-items: flex-start;
		gap: var(--space-8);
		color: var(--color-text);
		font: var(--text-body);
	}
	.check.warn {
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
		font: var(--text-caption-medium);
	}
	.notice {
		padding: var(--space-10) var(--space-12);
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
		color: var(--color-text);
	}
	.notice.warn {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.note {
		color: var(--color-text-faint);
	}
	.progress-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8);
	}
	.meter {
		width: 100%;
		height: var(--height-meter);
		overflow: hidden;
		border-radius: var(--radius-round);
		background-color: var(--color-sunken);
	}
	.fill {
		height: 100%;
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
	}
	.meta {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	.badge {
		display: inline-flex;
		align-items: center;
		min-height: var(--height-badge);
		padding: 0 var(--space-8);
		border-radius: var(--radius-badge);
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
		font: var(--text-caption-medium);
	}
	.badge.danger {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
	.badge.ok {
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
