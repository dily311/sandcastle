<script lang="ts">
	import type {
		LinkPairingV1,
		LinkPeerV1_Serialize as LinkPeer,
		LinkPingV1,
		LinkRemoteHostV1,
		LinkRoleV1,
		LinkStatusV1_Serialize as LinkStatus,
	} from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { ago } from "$/ui/time";
	import Group from "./Group.svelte";
	import PairDialog from "./PairDialog.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const POLL_INTERVAL_MS = 3000;
	const FIREWALL_HINT_MS = 30_000;
	const ROLES: readonly LinkRoleV1[] = ["chat", "manage", "transfer_only"];

	const { commands } = useApp();

	let status = $state.raw<LinkStatus | null>(null);
	let initialized = $state(false);
	let busy = $state<string | null>(null);

	// Host form state
	let hostName = $state("");
	let selectedAddrs = $state<string[]>([]);
	let fixedPort = $state("37912");
	let fixedViewPort = $state("37913");
	let defaultRole = $state<LinkRoleV1>("chat");

	// Active pairing dialog
	let pairing = $state.raw<LinkPairingV1 | null>(null);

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

	const roleOptions = $derived(ROLES.map(value => ({ value, label: t(`link.role.${value}`) })));
	const hostRunning = $derived(Boolean(status?.running));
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
		try {
			const next = await commands.deviceLinkStatusV1();
			status = next;
			syncFormFromStatus(next);
		} catch (error) {
			if (!silent) showError(t("error.load"), error);
		}
	}

	$effect(() => {
		void load();
	});

	// Poll status while host is running so pending browser approvals and new peers appear automatically.
	$effect(() => {
		if (!hostRunning) return;
		const timer = setInterval(() => {
			void load(true);
		}, POLL_INTERVAL_MS);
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

	async function pingHost(host: LinkRemoteHostV1) {
		if (pingingHostId) return;
		pingingHostId = host.hostId;
		try {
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

	function formatTime(msStr: string): string {
		const ms = Number(msStr);
		return ms > 0 ? ago(ms, language()) : t("link.neverSeen");
	}
</script>

<Section title={t("settings.link")} lead={t("link.lead")}>
	{#snippet actions()}
		<Button disabled={busy !== null} onclick={() => load()}>{t("link.refresh")}</Button>
	{/snippet}

	{#if status}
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
								<Button disabled={pingingHostId !== null || busy !== null} onclick={() => pingHost(host)}>
									{pingingHostId === host.hostId ? t("link.pinging") : t("link.ping")}
								</Button>
								<Button look="danger" disabled={busy !== null} onclick={() => forgetHost(host)}>{t("link.forget")}</Button>
							</div>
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
	.actions {
		display: flex;
		flex-wrap: wrap;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
