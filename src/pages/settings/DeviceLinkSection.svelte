<script lang="ts">
	import type {
		BackupRestoreModeV1,
		LinkPairingV1,
		LinkPeerV1_Serialize as LinkPeer,
		LinkPingV1,
		LinkRemoteHostV1,
		LinkRoleV1,
		LinkStatusV1_Serialize as LinkStatus,
		LinkTransferV1_Serialize as LinkTransfer,
	} from "$/lib/bindings";
	import { allowLocalNetwork, connectAppRemote, disconnectRemote } from "$/app/link.svelte";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { ago } from "$/ui/time";
	import Group from "./Group.svelte";
	import LanDiscovery from "./LanDiscovery.svelte";
	import PairDialog from "./PairDialog.svelte";
	import Row from "./Row.svelte";
	import SavedHostAddresses from "./SavedHostAddresses.svelte";
	import Section from "./Section.svelte";
	import TransferDialog from "./TransferDialog.svelte";
	import { formatBytes, formatCountdown, isCancellableStage, isTerminalStage, progressPercent } from "./transferFormat";

	const POLL_INTERVAL_MS = 3000;
	const FIREWALL_HINT_MS = 30_000;
	const ROLES: readonly LinkRoleV1[] = ["chat", "manage", "transfer_only"];

	const app = useApp();
	const { commands } = app;
	const remoteInfo = $derived(app.transport.remoteInfo ?? null);
	const isRemote = $derived(Boolean(app.transport.remote));

	let status = $state.raw<LinkStatus | null>(null);
	let transfers = $state.raw<LinkTransfer[]>([]);
	let initialized = $state(false);
	let busy = $state<string | null>(null);

	// Host form state
	let hostName = $state("");
	let selectedAddrs = $state<string[]>([]);
	let fixedPort = $state("37912");
	let fixedViewPort = $state("37913");
	let defaultRole = $state<LinkRoleV1>("chat");

	// Active pairing & transfer dialogs
	let pairing = $state.raw<LinkPairingV1 | null>(null);
	let transferHost = $state.raw<LinkRemoteHostV1 | null>(null);

	// Per-session host upload restore approval controls
	let restoreChoices = $state<Record<string, { mode: BackupRestoreModeV1; confirmReplace: boolean }>>({});
	let nowMs = $state(Date.now());

	// 30s firewall notice when host is running with 0 peers
	let showFirewallHint = $state(false);

	// Client pairing form state
	let clientName = $state("");
	let qrUri = $state("");
	let manualAddress = $state("");
	let manualPort = $state("37912");
	let manualPairingId = $state("");
	let manualCode = $state("");

	// Per-host ping results
	let pingResults = $state<Record<string, LinkPingV1>>({});
	let pingingHostId = $state<string | null>(null);
	let editingHostId = $state<string | null>(null);

	/** This PC's sync folder is the Device Link mailbox, so LAN peers sync through it. */
	let lanHub = $state<{ mailboxPath: string; active: boolean } | null>(null);

	const roleOptions = $derived(ROLES.map(value => ({ value, label: t(`link.role.${value}`) })));
	const restoreModeOptions = $derived<{ value: BackupRestoreModeV1; label: string }[]>([
		{ value: "merge", label: t("link.transfer.modeMerge") },
		{ value: "replace", label: t("link.transfer.modeReplace") },
	]);
	const hostRunning = $derived(Boolean(status?.running));
	const hostTransfers = $derived(transfers.filter(item => item.localHost));
	const pendingUploadRestores = $derived(hostTransfers.filter(item => item.stage === "awaiting_host_approval"));
	const pendingSecretsGrants = $derived(
		hostTransfers.filter(item => item.pendingSecrets?.stage === "awaiting_host_grant_approval"),
	);
	const pendingSecretsUploads = $derived(
		hostTransfers.filter(item => item.pendingSecrets?.stage === "awaiting_host_secrets_approval"),
	);
	const hasPendingSecrets = $derived(pendingSecretsGrants.length > 0 || pendingSecretsUploads.length > 0);
	const hasActiveTransfer = $derived(transfers.some(item => !isTerminalStage(item.stage) || Boolean(item.pendingSecrets)));
	const awaitingFirstPeer = $derived(Boolean(status?.running && status.peers.length === 0));
	const activeAddresses = $derived(
		status?.lastBindAddrs.length ? status.lastBindAddrs : selectedAddrs.length ? selectedAddrs : (status?.interfaces ?? []),
	);
	const canPairManual = $derived(
		Boolean(
			manualAddress.trim() &&
				Number(manualPort) >= 1 &&
				Number(manualPort) <= 65535 &&
				manualPairingId.trim() &&
				manualCode.trim().length >= 6 &&
				clientName.trim(),
		),
	);

	function syncFormFromStatus(next: LinkStatus) {
		if (!initialized) {
			hostName = next.hostName || "Sandcastle";
			clientName ||= next.hostName || "Sandcastle";
			fixedPort = String(next.fixedPort);
			fixedViewPort = String(next.fixedViewPort);
			defaultRole = next.defaultRole;
			const preferred = next.lastBindAddrs.filter(addr => next.interfaces.includes(addr));
			selectedAddrs = preferred.length ? preferred : next.interfaces.slice(0, 1);
			initialized = true;
			return;
		}
		if (next.running) {
			hostName = next.hostName;
			fixedPort = String(next.fixedPort);
			fixedViewPort = String(next.fixedViewPort);
			defaultRole = next.defaultRole;
			if (next.lastBindAddrs.length) selectedAddrs = [...next.lastBindAddrs];
		}
	}

	async function load(silent = false) {
		if (isRemote) return;
		try {
			const [next, nextTransfers] = await Promise.all([
				commands.deviceLinkStatusV1(),
				commands.deviceLinkTransferStatusV1().catch(() => [] as LinkTransfer[]),
			]);
			status = next;
			transfers = nextTransfers;
			syncFormFromStatus(next);
		} catch (error) {
			if (!silent) showError(t("error.load"), error);
		}
	}

	async function loadLanHub() {
		try {
			const [mailbox, sync] = await Promise.all([commands.deviceLinkHostMailboxPathV1(), commands.syncGetStatusV1()]);
			lanHub = { mailboxPath: mailbox.mailboxPath, active: sync.targetKind === "folder" && sync.folderPath === mailbox.mailboxPath };
		} catch {
			lanHub = null;
		}
	}

	async function useLanHub() {
		if (busy || !lanHub) return;
		busy = "lanHub";
		try {
			await commands.syncConfigureV1({ targetKind: "folder", folderPath: lanHub.mailboxPath });
			showInfo(t("link.lanHubDone"));
			await loadLanHub();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	function fillManual(address: string, port: number) {
		manualAddress = address;
		manualPort = String(port);
	}

	async function hostAddressesSaved() {
		editingHostId = null;
		await load(true);
	}

	$effect(() => {
		if (isRemote) return;
		void load();
		void loadLanHub();
	});

	// Poll status while host is running or transfers are active so approvals and progress appear automatically.
	$effect(() => {
		if (isRemote || (!hostRunning && !hasActiveTransfer)) return;
		const timer = setInterval(() => {
			void load(true);
		}, POLL_INTERVAL_MS);
		return () => clearInterval(timer);
	});

	// Tick 1s countdown while any 60s secrets approval card is visible.
	$effect(() => {
		if (!hasPendingSecrets) return;
		nowMs = Date.now();
		const timer = setInterval(() => {
			nowMs = Date.now();
		}, 1000);
		return () => clearInterval(timer);
	});

	// Show Windows Defender firewall check hint after 30s running with 0 connected peers.
	$effect(() => {
		if (!awaitingFirstPeer) {
			showFirewallHint = false;
			return;
		}
		const timer = setTimeout(() => {
			showFirewallHint = true;
		}, FIREWALL_HINT_MS);
		return () => clearTimeout(timer);
	});

	function toggleAddr(addr: string) {
		selectedAddrs = selectedAddrs.includes(addr) ? selectedAddrs.filter(item => item !== addr) : [...selectedAddrs, addr];
	}

	async function toggleHost(enable: boolean) {
		if (busy) return;
		if (!enable) {
			busy = "stop";
			try {
				await commands.deviceLinkStopHostV1();
				pairing = null;
				showInfo(t("link.hostStoppedToast"));
				await load();
			} catch (error) {
				showError(t("error.save"), error);
			} finally {
				busy = null;
			}
			return;
		}

		const bindAddrs = selectedAddrs.filter(addr => status?.interfaces.includes(addr) ?? true);
		if (!bindAddrs.length) {
			showError(t("error.save"), t("link.selectInterface"));
			return;
		}
		const port = Number(fixedPort);
		const viewPort = Number(fixedViewPort);
		if (!Number.isInteger(port) || !Number.isInteger(viewPort) || port < 1 || port > 65535 || viewPort < 1 || viewPort > 65535 || port === viewPort) {
			showError(t("error.save"), t("link.invalidPort"));
			return;
		}

		busy = "start";
		try {
			await commands.deviceLinkStartHostV1({
				hostName: hostName.trim() || "Sandcastle",
				bindAddrs,
				fixedPort: port,
				fixedViewPort: viewPort,
				defaultRole,
			});
			showInfo(t("link.hostStarted"));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function createPairing() {
		if (busy) return;
		busy = "pair";
		try {
			pairing = await commands.deviceLinkCreatePairingV1();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function cancelPairing() {
		try {
			await commands.deviceLinkCancelPairingV1();
			pairing = null;
			showInfo(t("link.pairingCancelled"));
			await load(true);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	async function decideBrowser(requestId: string, approve: boolean) {
		if (busy) return;
		busy = approve ? "approve" : "reject";
		try {
			if (approve) {
				await commands.deviceLinkApproveBrowserV1(requestId);
				showInfo(t("link.browserApproved"));
			} else {
				await commands.deviceLinkRejectBrowserV1(requestId);
				showInfo(t("link.browserRejected"));
			}
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function revokePeer(peer: LinkPeer) {
		if (busy) return;
		busy = `revoke:${peer.peerId}`;
		try {
			await commands.deviceLinkRevokePeerV1(peer.peerId);
			showInfo(t("link.peerRevoked", { name: peer.name }));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function pairByQr(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !qrUri.trim() || !clientName.trim()) return;
		busy = "pairQr";
		try {
			await allowLocalNetwork(commands);
			const host = await commands.deviceLinkPairQrV1(qrUri.trim(), clientName.trim());
			qrUri = "";
			showInfo(t("link.paired", { name: host.hostName }));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function pairManually(event: SubmitEvent) {
		event.preventDefault();
		if (busy || !canPairManual) return;
		busy = "pairManual";
		try {
			await allowLocalNetwork(commands);
			const host = await commands.deviceLinkPairManualV1({
				address: manualAddress.trim(),
				port: Number(manualPort),
				pairingId: manualPairingId.trim(),
				code: manualCode.trim(),
				clientName: clientName.trim(),
			});
			manualPairingId = "";
			manualCode = "";
			showInfo(t("link.paired", { name: host.hostName }));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function openTransfer(host: LinkRemoteHostV1) {
		try {
			await allowLocalNetwork(commands);
			transferHost = host;
		} catch (error) {
			showError(t("error.load"), error);
		}
	}

	async function pingHost(host: LinkRemoteHostV1) {
		if (pingingHostId) return;
		pingingHostId = host.hostId;
		try {
			await allowLocalNetwork(commands);
			const result = await commands.deviceLinkPingHostV1(host.hostId);
			pingResults = { ...pingResults, [host.hostId]: result };
			showInfo(t("link.pingOk", { name: result.hostName, role: t(`link.role.${result.role}`) }));
			await load(true);
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			pingingHostId = null;
		}
	}

	async function forgetHost(host: LinkRemoteHostV1) {
		if (busy) return;
		busy = `forget:${host.hostId}`;
		try {
			await commands.deviceLinkForgetHostV1(host.hostId);
			const next = { ...pingResults };
			delete next[host.hostId];
			pingResults = next;
			showInfo(t("link.hostForgotten", { name: host.hostName }));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	function restoreChoice(sessionId: string): { mode: BackupRestoreModeV1; confirmReplace: boolean } {
		return restoreChoices[sessionId] ?? { mode: "merge", confirmReplace: false };
	}

	function setRestoreMode(sessionId: string, mode: BackupRestoreModeV1) {
		restoreChoices = { ...restoreChoices, [sessionId]: { mode, confirmReplace: false } };
	}

	function setRestoreConfirm(sessionId: string, confirmReplace: boolean) {
		const prev = restoreChoice(sessionId);
		restoreChoices = { ...restoreChoices, [sessionId]: { ...prev, confirmReplace } };
	}

	async function decideUploadRestore(sessionId: string, approve: boolean) {
		if (busy) return;
		const choice = restoreChoice(sessionId);
		if (approve && choice.mode === "replace" && !choice.confirmReplace) {
			showError(t("error.save"), t("error.LINK_CONFIRM_REPLACE"));
			return;
		}
		busy = `${approve ? "approveRestore" : "rejectRestore"}:${sessionId}`;
		try {
			if (approve) {
				await commands.deviceLinkApproveUploadRestoreV1(sessionId, choice.mode, choice.mode === "replace" && choice.confirmReplace);
				showInfo(t("link.transfer.restoreApproved"));
				await app.load();
			} else {
				await commands.deviceLinkRejectUploadRestoreV1(sessionId);
				showInfo(t("link.transfer.restoreRejected"));
			}
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function decideSecretsGrant(grantId: string, approve: boolean) {
		if (busy) return;
		busy = `${approve ? "approveGrant" : "rejectGrant"}:${grantId}`;
		try {
			if (approve) {
				await commands.deviceLinkApproveSecretsGrantV1(grantId);
				showInfo(t("link.transfer.secretsGrantApproved"));
			} else {
				await commands.deviceLinkRejectSecretsGrantV1(grantId);
				showInfo(t("link.transfer.secretsGrantRejected"));
			}
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function decideSecretsUpload(grantId: string, approve: boolean) {
		if (busy) return;
		busy = `${approve ? "approveSecretsUpload" : "rejectSecretsUpload"}:${grantId}`;
		try {
			if (approve) {
				await commands.deviceLinkApproveSecretsUploadV1(grantId);
				showInfo(t("link.transfer.secretsUploadApproved"));
				await app.load();
			} else {
				await commands.deviceLinkRejectSecretsUploadV1(grantId);
				showInfo(t("link.transfer.secretsUploadRejected"));
			}
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function cancelHostTransfer(sessionId: string) {
		if (busy) return;
		busy = `cancelTransfer:${sessionId}`;
		try {
			await commands.deviceLinkCancelTransferV1(sessionId);
			showInfo(t("link.transfer.cancelledToast"));
			await load();
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			busy = null;
		}
	}

	async function connectChat(host: LinkRemoteHostV1) {
		if (busy || host.role === "transfer_only") return;
		busy = `connect:${host.hostId}`;
		try {
			await connectAppRemote(host.hostId);
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			busy = null;
		}
	}

	async function leaveRemoteSession() {
		if (busy) return;
		busy = "disconnect";
		try {
			await disconnectRemote();
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			busy = null;
		}
	}

	function formatTime(msStr: string): string {
		const ms = Number(msStr);
		return ms > 0 ? ago(ms, language()) : t("link.neverSeen");
	}
</script>

<Section title={t("settings.link")} lead={t("link.lead")}>
	{#snippet actions()}
		{#if !isRemote}
			<Button disabled={busy !== null} onclick={() => load()}>{t("link.refresh")}</Button>
		{/if}
	{/snippet}

	{#if isRemote && remoteInfo}
		<section class="alert-card" aria-label={t("link.remote.activeTitle")}>
			<div class="alert-head">
				<strong>{t("link.remote.activeTitle")}</strong>
				<p>{t("link.remote.activeHelp", { name: remoteInfo.hostName })}</p>
			</div>
			<dl class="pending-meta">
				<div>
					<dt>{t("link.hostName")}</dt>
					<dd>{remoteInfo.hostName}</dd>
				</div>
				<div>
					<dt>{t("link.defaultRole")}</dt>
					<dd><span class="badge role">{t(`link.role.${remoteInfo.role}`)}</span></dd>
				</div>
			</dl>
			<div class="actions">
				<Button look="primary" disabled={busy !== null} onclick={leaveRemoteSession}>
					{remoteInfo.mode === "app" ? t("link.remote.backToLocal") : t("link.remote.disconnect")}
				</Button>
			</div>
		</section>
	{:else if status}
		{#if status.pendingBrowser}
			{@const pending = status.pendingBrowser}
			<section class="alert-card" role="alert" aria-label={t("link.browserPendingTitle")}>
				<div class="alert-head">
					<strong>{t("link.browserPendingTitle")}</strong>
					<p>{t("link.browserPendingHelp")}</p>
				</div>
				<dl class="pending-meta">
					<div>
						<dt>{t("link.browserClient")}</dt>
						<dd>{pending.clientName}</dd>
					</div>
					<div>
						<dt>{t("link.browserRemoteIp")}</dt>
						<dd><code>{pending.remoteIp}</code></dd>
					</div>
					<div>
						<dt>{t("link.browserUserAgent")}</dt>
						<dd><code>{pending.userAgent}</code></dd>
					</div>
				</dl>
				<div class="actions">
					<Button look="danger" disabled={busy !== null} onclick={() => decideBrowser(pending.requestId, false)}>{t("link.reject")}</Button>
					<Button look="primary" disabled={busy !== null} onclick={() => decideBrowser(pending.requestId, true)}>{t("link.approve")}</Button>
				</div>
			</section>
		{/if}

		{#each pendingUploadRestores as item (item.sessionId)}
			{@const choice = restoreChoice(item.sessionId)}
			<section class="alert-card" role="alert" aria-label={t("link.transfer.hostRestoreTitle")}>
				<div class="alert-head">
					<strong>{t("link.transfer.hostRestoreTitle")}</strong>
					<p>{t("link.transfer.hostRestoreHelp", { peer: item.peerName })}</p>
				</div>
				<dl class="pending-meta">
					<div>
						<dt>{t("link.transfer.archiveSize")}</dt>
						<dd>{formatBytes(item.byteLen)}</dd>
					</div>
					<div>
						<dt>{t("link.transfer.archiveSha")}</dt>
						<dd><code>{item.archiveSha256.slice(0, 16)}</code></dd>
					</div>
					<div>
						<dt>{t("link.transfer.progressTitle")}</dt>
						<dd>
							{t("link.transfer.manifest", {
								stories: String(item.stories),
								people: String(item.people),
								events: String(item.events),
								libraries: String(item.libraries),
								blobs: String(item.blobs),
							})}
						</dd>
					</div>
				</dl>
				<RadioGroup
					label={t("link.transfer.restoreMode")}
					value={choice.mode}
					options={restoreModeOptions}
					onchange={mode => setRestoreMode(item.sessionId, mode)}
				/>
				{#if choice.mode === "replace"}
					<label class="confirm-check">
						<input
							type="checkbox"
							checked={choice.confirmReplace}
							onchange={e => setRestoreConfirm(item.sessionId, e.currentTarget.checked)}
						/>
						<span>{t("link.transfer.confirmReplace")}</span>
					</label>
				{/if}
				<div class="actions">
					<Button look="danger" disabled={busy !== null} onclick={() => decideUploadRestore(item.sessionId, false)}>{t("link.reject")}</Button>
					<Button
						look={choice.mode === "replace" ? "danger" : "primary"}
						disabled={busy !== null || (choice.mode === "replace" && !choice.confirmReplace)}
						onclick={() => decideUploadRestore(item.sessionId, true)}
					>
						{t("link.transfer.approveRestore")}
					</Button>
				</div>
			</section>
		{/each}

		{#each pendingSecretsGrants as item (item.pendingSecrets?.grantId ?? item.sessionId)}
			{#if item.pendingSecrets}
				{@const pending = item.pendingSecrets}
				{@const timer = formatCountdown(pending.expiresAtMs, nowMs)}
				<section class="alert-card" role="alert" aria-label={t("link.transfer.hostSecretsGrantTitle")}>
					<div class="alert-head">
						<strong>{t("link.transfer.hostSecretsGrantTitle")}</strong>
						<p>{t("link.transfer.hostSecretsGrantHelp", { peer: item.peerName })}</p>
					</div>
					<p class="countdown" class:expired={timer.expired}>
						{timer.expired ? t("link.expired") : t("link.expiresIn", { time: timer.text })}
					</p>
					<ul class="secret-list">
						{#each pending.profiles as profile (profile.profileId)}
							<li>
								<b>{profile.name}</b>
								<code>{profile.boundTarget}</code>
							</li>
						{/each}
					</ul>
					<div class="actions">
						<Button look="danger" disabled={busy !== null} onclick={() => decideSecretsGrant(pending.grantId, false)}>{t("link.reject")}</Button>
						<Button look="primary" disabled={busy !== null || timer.expired} onclick={() => decideSecretsGrant(pending.grantId, true)}>
							{t("link.transfer.approveSecretsGrant")}
						</Button>
					</div>
				</section>
			{/if}
		{/each}

		{#each pendingSecretsUploads as item (item.pendingSecrets?.grantId ?? item.sessionId)}
			{#if item.pendingSecrets}
				{@const pending = item.pendingSecrets}
				{@const timer = formatCountdown(pending.expiresAtMs, nowMs)}
				<section class="alert-card" role="alert" aria-label={t("link.transfer.hostSecretsUploadTitle")}>
					<div class="alert-head">
						<strong>{t("link.transfer.hostSecretsUploadTitle")}</strong>
						<p>{t("link.transfer.hostSecretsUploadHelp", { peer: item.peerName })}</p>
					</div>
					<p class="countdown" class:expired={timer.expired}>
						{timer.expired ? t("link.expired") : t("link.expiresIn", { time: timer.text })}
					</p>
					<ul class="secret-list">
						{#each pending.profiles as profile (profile.profileId)}
							<li>
								<b>{profile.name}</b>
								<code>{profile.boundTarget}</code>
							</li>
						{/each}
					</ul>
					<div class="actions">
						<Button look="danger" disabled={busy !== null} onclick={() => decideSecretsUpload(pending.grantId, false)}>{t("link.reject")}</Button>
						<Button look="primary" disabled={busy !== null || timer.expired} onclick={() => decideSecretsUpload(pending.grantId, true)}>
							{t("link.transfer.approveSecretsUpload")}
						</Button>
					</div>
				</section>
			{/if}
		{/each}

		<Group title={t("link.hostTitle")}>
			<Row
				label={t("link.hostToggle")}
				help={status.running
					? t("link.hostRunning", { addrs: activeAddresses.join(", "), port: String(status.fixedPort) })
					: t("link.hostStopped")}
			>
				<Switch label={t("link.hostToggle")} checked={status.running} disabled={busy !== null} onchange={toggleHost} />
			</Row>

			<Row label={t("link.addDevice")} help={t("link.addDeviceHelp")}>
				<Button look="primary" disabled={!status.running || busy !== null} onclick={createPairing}>{t("link.addDevice")}</Button>
			</Row>

			{#if showFirewallHint}
				<p class="notice warn" role="status">{t("link.firewallNotice")}</p>
			{/if}

			<div class="field">
				{#if status.running}
					<p>{t("link.stopToEdit")}</p>
				{/if}
				<TextField label={t("link.hostName")} bind:value={hostName} disabled={status.running} />

				<fieldset class="interfaces" disabled={status.running}>
					<legend>{t("link.interfaces")}</legend>
					<p>{t("link.interfacesHelp")}</p>
					{#if status.interfaces.length}
						<div class="checks">
							{#each status.interfaces as addr (addr)}
								<label class="check">
									<input type="checkbox" checked={selectedAddrs.includes(addr)} onchange={() => toggleAddr(addr)} />
									<code>{addr}</code>
								</label>
							{/each}
						</div>
					{:else}
						<p>{t("link.noInterfaces")}</p>
					{/if}
				</fieldset>

				<div class="grid">
					<TextField label={t("link.fixedPort")} type="number" min="1" max="65535" bind:value={fixedPort} disabled={status.running} />
					<TextField label={t("link.viewPort")} type="number" min="1" max="65535" bind:value={fixedViewPort} disabled={status.running} />
				</div>
			</div>

			<Row label={t("link.defaultRole")}>
				<Select
					label={t("link.defaultRole")}
					value={defaultRole}
					options={roleOptions}
					onchange={next => {
						if (!status?.running) defaultRole = next;
					}}
				/>
			</Row>

			{#if lanHub}
				<Row label={t("link.lanHubTitle")} help={t("link.lanHubHelp")}>
					{#if lanHub.active}
						<span class="badge ok">{t("link.lanHubActive")}</span>
					{:else}
						<Button disabled={busy !== null} onclick={useLanHub}>{t("link.lanHubUse")}</Button>
					{/if}
				</Row>
			{/if}

			<p class="tailscale">{t("link.tailscaleHint")}</p>
		</Group>

		<Group title={t("link.peersTitle")}>
			{#if status.peers.length}
				<ul class="items">
					{#each status.peers as peer (peer.peerId)}
						<li class="item">
							<div class="info">
								<div class="head">
									<b>{peer.name}</b>
									<span class="badge">{t(`link.kind.${peer.kind}`)}</span>
									<span class="badge role">{t(`link.role.${peer.role}`)}</span>
								</div>
								<span class="sub">
									{t("link.lastSeen", { time: formatTime(peer.lastSeenAtMs) })}
									{#if peer.remoteIp}
										· <code>{peer.remoteIp}</code>
									{/if}
								</span>
							</div>
							<Button look="danger" disabled={busy !== null} onclick={() => revokePeer(peer)}>{t("link.revoke")}</Button>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="empty">{t("link.noPeers")}</p>
			{/if}
		</Group>

		{#if hostTransfers.length}
			<Group title={t("link.transfer.hostActivityTitle")}>
				<ul class="items">
					{#each hostTransfers as item (item.sessionId)}
						{@const pct = progressPercent(item.committedOffset, item.byteLen)}
						<li class="item">
							<div class="info">
								<div class="head">
									<b>{item.peerName}</b>
									<span class="badge">
										{item.direction === "upload_to_host" ? t("link.transfer.send") : t("link.transfer.receive")}
									</span>
									<span class="badge role">{t(`link.transfer.stage.${item.stage}`)}</span>
								</div>
								{#if Number(item.byteLen) > 0}
									<span class="sub">
										{t("link.transfer.bytesProgress", {
											done: formatBytes(item.committedOffset),
											total: formatBytes(item.byteLen),
											percent: String(pct),
										})}
									</span>
								{/if}
								{#if item.error}
									<span class="sub err">{explain({ code: item.error })}</span>
								{/if}
							</div>
							{#if isCancellableStage(item.stage)}
								<Button look="danger" disabled={busy !== null} onclick={() => cancelHostTransfer(item.sessionId)}>
									{t("link.transfer.cancel")}
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			</Group>
		{/if}

		<Group title={t("link.clientTitle")}>
			<div class="field">
				<TextField label={t("link.clientName")} bind:value={clientName} />
			</div>

			<form class="subform" onsubmit={pairByQr}>
				<h4>{t("link.pairQrTitle")}</h4>
				<TextField label={t("link.qrUriLabel")} placeholder={t("link.qrUriPlaceholder")} bind:value={qrUri} />
				<div class="actions">
					<Button look="primary" type="submit" disabled={!qrUri.trim() || !clientName.trim() || busy !== null}>{t("link.pairQrSubmit")}</Button>
				</div>
			</form>

			<form class="subform" onsubmit={pairManually}>
				<h4>{t("link.pairManualTitle")}</h4>
				<div class="grid">
					<TextField label={t("link.address")} placeholder={t("link.addressPlaceholder")} bind:value={manualAddress} />
					<TextField label={t("link.port")} type="number" min="1" max="65535" bind:value={manualPort} />
				</div>
				<div class="grid">
					<TextField label={t("link.pairingId")} bind:value={manualPairingId} />
					<TextField label={t("link.spake2Code")} maxlength={6} inputmode="numeric" bind:value={manualCode} />
				</div>
				<div class="actions">
					<Button type="submit" disabled={!canPairManual || busy !== null}>{t("link.pairManualSubmit")}</Button>
				</div>
			</form>

			<LanDiscovery hosts={status.hosts} disabled={busy !== null} onapplied={() => load(true)} onfill={fillManual} />
		</Group>

		<Group title={t("link.hostsTitle")}>
			{#if status.hosts.length}
				<ul class="items">
					{#each status.hosts as host (host.hostId)}
						{@const ping = pingResults[host.hostId]}
						<li class="item">
							<div class="info">
								<div class="head">
									<b>{host.hostName}</b>
									<span class="badge role">{t(`link.role.${host.role}`)}</span>
									{#if ping}
										<span class="badge ok">{t("link.pingOk", { name: ping.hostName, role: t(`link.role.${ping.role}`) })}</span>
									{/if}
								</div>
								<span class="sub">
									<code>{host.addresses.join(", ")}:{host.port}</code> · {t("link.lastConnected", { time: formatTime(host.lastConnectedMs) })}
								</span>
							</div>
							<div class="actions">
								<Button
									look="primary"
									disabled={busy !== null || host.role === "transfer_only"}
									title={host.role === "transfer_only" ? t("link.remote.transferOnlyHint") : undefined}
									onclick={() => connectChat(host)}
								>
									{busy === `connect:${host.hostId}` ? t("link.remote.connecting") : t("link.remote.connectChat")}
								</Button>
								<Button disabled={busy !== null} onclick={() => openTransfer(host)}>{t("link.transfer.open")}</Button>
								<Button
									disabled={busy !== null}
									aria-expanded={editingHostId === host.hostId}
									onclick={() => (editingHostId = editingHostId === host.hostId ? null : host.hostId)}
								>
									{t("link.editAddresses")}
								</Button>
								<Button disabled={pingingHostId !== null || busy !== null} onclick={() => pingHost(host)}>
									{pingingHostId === host.hostId ? t("link.pinging") : t("link.ping")}
								</Button>
								<Button look="danger" disabled={busy !== null} onclick={() => forgetHost(host)}>{t("link.forget")}</Button>
							</div>
							{#if editingHostId === host.hostId}
								<SavedHostAddresses {host} onsaved={hostAddressesSaved} oncancel={() => (editingHostId = null)} />
							{/if}
						</li>
					{/each}
				</ul>
			{:else}
				<p class="empty">{t("link.noHosts")}</p>
			{/if}
		</Group>
	{/if}
</Section>

{#if pairing && status}
	<PairDialog
		{pairing}
		addresses={activeAddresses}
		port={status.fixedPort}
		oncancel={cancelPairing}
		onclose={() => (pairing = null)}
	/>
{/if}

{#if transferHost}
	<TransferDialog
		host={transferHost}
		onupdated={() => load(true)}
		onclose={() => (transferHost = null)}
	/>
{/if}

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	code {
		font: var(--text-code);
	}
	.alert-card {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-16);
		border: var(--stroke-thick) solid var(--color-accent);
		border-radius: var(--radius-card);
		background-color: var(--color-accent-soft);
	}
	.alert-head {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	.alert-head strong {
		color: var(--color-accent-text);
		font: var(--text-body-strong);
	}
	.pending-meta {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		margin: 0;
	}
	.pending-meta > div {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
		align-items: baseline;
	}
	dt {
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	dd {
		margin: 0;
		color: var(--color-text);
		font: var(--text-body);
		overflow-wrap: anywhere;
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-12) 0;
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.field:first-child {
		border-top: 0;
	}
	.interfaces {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		margin: 0;
		padding: 0;
		border: 0;
	}
	legend {
		padding: 0;
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	.checks {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8) var(--space-16);
	}
	.check {
		display: inline-flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-control);
		color: var(--color-text);
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(var(--width-tile), 1fr));
		gap: var(--space-12);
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
	.tailscale {
		padding: var(--space-8) 0 var(--space-12);
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.subform {
		display: flex;
		flex-direction: column;
		gap: var(--space-10);
		padding: var(--space-12) 0;
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	h4 {
		margin: 0;
		color: var(--color-text);
		font: var(--text-body-medium);
	}
	.items {
		display: flex;
		flex-direction: column;
		list-style: none;
	}
	.item {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-16);
		padding: var(--space-12) 0;
	}
	.item + .item {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.info {
		display: flex;
		flex: 1 1 var(--width-tile);
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
	}
	b {
		font: var(--text-body-medium);
	}
	.sub {
		color: var(--color-text-soft);
		font: var(--text-caption);
		overflow-wrap: anywhere;
	}
	.badge {
		display: inline-flex;
		align-items: center;
		min-height: var(--height-badge);
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
		font: var(--text-caption-medium);
	}
	.badge.role,
	.badge.ok {
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	.empty {
		padding: var(--space-12) 0;
	}
	.confirm-check {
		display: flex;
		align-items: flex-start;
		gap: var(--space-8);
		padding: var(--space-8) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
		font: var(--text-caption-medium);
	}
	.countdown {
		color: var(--color-text);
		font: var(--text-caption-strong);
	}
	.countdown.expired,
	.err {
		color: var(--color-danger-text);
	}
	.secret-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-6);
		list-style: none;
	}
	.secret-list li {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
		align-items: baseline;
		padding: var(--space-6) var(--space-10);
		border-radius: var(--radius-control);
		background-color: var(--color-card);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
