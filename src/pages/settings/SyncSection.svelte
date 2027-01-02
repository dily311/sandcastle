<script lang="ts">
	import type { LinkRemoteHostV1 as LanHost, SyncConflictActionV1 as Action, SyncMergeRecordV1_Serialize as Conflict, SyncOAuthStartResultV1 as Login, SyncStatusV1_Serialize as Status, SyncTargetKindV1 as Target } from "$/lib/bindings";
	import { allowLocalNetwork } from "$/app/link.svelte";
	import { useApp } from "$/app/state.svelte";
	import { platformOf } from "$/app/music";
	import { isRemoteCommands } from "$/lib/ipc/remoteTransport";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { ago } from "$/ui/time";
	import { parse } from "$/app/people";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";

	const app = useApp();
	const { commands, tasks } = app;
	let status = $state.raw<Status | null>(null);
	let conflicts = $state.raw<Conflict[]>([]);
	let folder = $state("");
	let passphrase = $state("");
	let locking = $state(false);
	/** Picked, but not saved while what it needs is missing. */
	let picked = $state<Target | null>(null);
	const target = $derived(picked ?? status?.targetKind ?? "none");
	/** The Explorer copies a path in quotes. */
	const path = $derived(folder.trim().replace(/^"(.*)"$/, "$1"));
	const whole = $derived(/^([a-z]:[\\/]|\\\\|\/)/i.test(path));
	const saved = $derived(status !== null && target === status.targetKind && (target !== "folder" || path === status.folderPath));
	const canBrowse = platformOf() === "windows" && !isRemoteCommands(commands);
	let browsing = $state(false);
	async function browseFolder() {
		if (browsing) return;
		browsing = true;
		try {
			const selected = await commands.syncPickFolderV1();
			if (selected !== null && target === "folder") {
				const prev = folder;
				folder = selected;
				const ok = await configure("folder", { folderPath: selected });
				if (!ok && !switching) folder = prev;
			}
		} catch (error) {
			showError(t("error.load"), error);
		} finally {
			browsing = false;
		}
	}
	let clientId = $state("");
	let clientSecret = $state("");
	let login = $state.raw<Login | null>(null);
	/** The folder is empty: this device would be the first one there. */
	let asking = $state(false);
	/** Paired PCs whose role may read and write the LAN mailbox. */
	let lanHosts = $state.raw<LanHost[]>([]);
	let lanBusy = $state(false);
	const lanHost = $derived(lanHosts.find(host => host.hostId === status?.lanPeerId));

	const run = $derived(tasks.snapshot?.tasks.filter(task => task.taskType.startsWith("sync")).reduce<NonNullable<typeof tasks.snapshot>["tasks"][number] | undefined>((a, b) => (!a || BigInt(b.createdAtMs) > BigInt(a.createdAtMs) ? b : a), undefined));
	const running = $derived(run?.status === "pending" || run?.status === "running");
	/** Pictures the last run brought back, and those it found nowhere. */
	const pictures = $derived.by(() => {
		const { blobsRestored, blobsLost } = parse((run?.status === "completed" && run.resultText) || "{}");
		return { restored: Number(blobsRestored) || 0, lost: Number(blobsLost) || 0 };
	});
	const stamp = $derived(`${run?.id}:${run?.status}`);
	let seen = "";
	$effect(() => {
		const now = stamp;
		void load().then(() => {
			// Other devices may have written into stories that are open here.
			if (seen && seen !== now && run?.status === "completed") void app.load().then(app.touch);
			seen = now;
		});
	});
	async function load() {
		try {
			[status, conflicts] = await Promise.all([commands.syncGetStatusV1(), commands.syncListConflictsV1({ unresolvedOnly: true })]);
			folder ||= status.folderPath ?? "";
			clientId ||= status.driveClientId ?? "";
		} catch (error) {
			showError(t("error.load"), error);
		}
	}
	async function loadLanHosts() {
		try {
			lanHosts = (await commands.deviceLinkStatusV1()).hosts.filter(host => host.role !== "chat");
		} catch {
			lanHosts = [];
		}
	}
	$effect(() => {
		if (target === "lan_peer") void loadLanHosts();
	});
	async function pickLanHost(hostId: string) {
		if (lanBusy || !hostId) return;
		lanBusy = true;
		try {
			await allowLocalNetwork(commands);
			const info = await commands.deviceLinkLanSyncInfoV1(hostId);
			await configure("lan_peer", { lanPeerId: hostId, lanTargetKey: info.targetKey });
		} catch (error) {
			showError(t("error.save"), error);
		} finally {
			lanBusy = false;
		}
	}
	type More = { passphrase?: string; clearDriveToken?: boolean; lanPeerId?: string; lanTargetKey?: string; folderPath?: string | null };
	/** A place locked with another passphrase than this one's: it is switched to together with its own. */
	let switching = $state.raw<{ kind: Target; more: More } | null>(null);
	async function configure(targetKind: Target, more: More = {}) {
		const folderPath = more.folderPath !== undefined ? more.folderPath : (path || null);
		try {
			status = await commands.syncConfigureV1({ targetKind, folderPath, driveClientId: clientId.trim() || null, driveAccountHint: status?.driveAccountHint, ...more });
			passphrase = "";
			picked = null;
			switching = null;
			return true;
		} catch (error) {
			if (!more.passphrase && moves(targetKind, more) && (error as { code?: string } | null)?.code === "SYNC_REKEY_NOT_SUPPORTED") {
				askPassphrase(targetKind, more);
				return false;
			}
			showError(t("error.save"), error);
			return false;
		}
	}
	/** Whether saving this would point sync at another place than the one in use, not only another kind. */
	function moves(kind: Target, more: More) {
		if (!status || kind !== status.targetKind) return true;
		if (kind === "folder") return (more.folderPath !== undefined ? more.folderPath : (path || null)) !== status.folderPath;
		if (kind === "google_drive") return (clientId.trim() || null) !== status.driveClientId;
		if (kind === "lan_peer") return (more.lanPeerId ?? status.lanPeerId) !== status.lanPeerId || (more.lanTargetKey ?? status.lanTargetKey) !== status.lanTargetKey;
		return false;
	}
	function askPassphrase(kind: Target, more: More = {}) {
		switching = moves(kind, more) ? { kind, more } : null;
		passphrase = "";
		locking = true;
	}
	function closeLock() {
		locking = false;
		switching = null;
	}
	/** Targets save immediately when they already have what they need. */
	function pick(kind: Target) {
		picked = kind;
		if (kind === "none" || (kind === "folder" && whole) || (kind === "google_drive" && clientId.trim()) || (kind === "lan_peer" && status?.lanPeerId && status.lanTargetKey)) void configure(kind);
	}
	async function sync(allowInitializeRemote = false) {
		asking = false;
		try {
			if (status?.targetKind === "lan_peer") await allowLocalNetwork(commands);
			await commands.syncStartV1({ requestId: crypto.randomUUID(), mode: "full", allowInitializeRemote });
			await tasks.resync();
		} catch (error) {
			showError(t("sync.failed"), error);
		}
	}
	async function connect() {
		if (!(await configure("google_drive"))) return;
		try {
			login = await commands.syncOauthStartV1({ clientId: clientId.trim(), clientSecret: clientSecret.trim() || null });
			clientSecret = "";
			status = await commands.syncOauthCompleteV1({ sessionId: login.sessionId, timeoutSecs: 300 });
			showInfo(t("sync.connected"));
		} catch (error) {
			showError(t("sync.connectFailed"), error);
		}
		login = null;
	}
	async function resolve(conflict: Conflict, action: Action) {
		try {
			await commands.syncResolveConflictV1({ conflictId: conflict.id, action });
			await app.load();
		} catch (error) {
			showError(t("error.save"), error);
		}
		await load();
	}
	const ready = $derived(status && (status.targetKind === "folder" ? !!status.folderPath : status.targetKind === "google_drive" ? status.hasDriveToken : status.targetKind === "lan_peer" ? !!status.lanPeerId && !!status.lanTargetKey : false) && status.hasPassphrase);
</script>

<Section title={t("settings.sync")}>
	{#if status}
		<Group>
			<Row label={t("sync.where")}><Select label={t("sync.where")} value={target} options={(["none", "folder", "google_drive", "lan_peer"] as const).map(value => ({ value, label: t(`sync.${value}`) }))} onchange={pick} /></Row>
			{#if target === "folder"}
				<div class="field">
					<div class="folder-pick">
						<TextField label={t("sync.folderPath")} placeholder={"D:\\Sync\\Sandcastle"} value={folder} readonly />
						<Button disabled={browsing || !canBrowse} onclick={browseFolder}>{t("music.pickFolder")}</Button>
					</div>
					{#if !whole}<p role="status">{t("sync.folderNeeded")}</p>{/if}
					<p>{t("sync.folderHelp")}</p>
				</div>
			{:else if target === "google_drive"}
				<div class="field">
					{#if status.hasDriveToken}
						<p>{t("sync.connected")}</p><div><Button onclick={() => configure("google_drive", { clearDriveToken: true })}>{t("sync.disconnect")}</Button></div>
					{:else}
						<p>{t("sync.driveHelp")}</p>
						<TextField label={t("sync.clientId")} bind:value={clientId} />
						<TextField label={t("sync.clientSecret")} type="password" autocomplete="off" bind:value={clientSecret} />
						<div><Button disabled={!clientId.trim() || login !== null} onclick={connect}>{t(login ? "sync.waiting" : "sync.connect")}</Button></div>
						{#if login}<p>{t("sync.openLink")} <a href={login.authUrl} target="_blank" rel="noreferrer">{t("sync.link")}</a></p>{/if}
					{/if}
				</div>
			{:else if target === "lan_peer"}
				{#if lanHosts.length}
					<Row label={t("sync.lanHost")}>
						<Select
							label={t("sync.lanHost")}
							value={lanHost?.hostId ?? ""}
							options={[...(lanHost ? [] : [{ value: "", label: t("sync.lanPick") }]), ...lanHosts.map(host => ({ value: host.hostId, label: `${host.hostName} · ${host.addresses[0] ?? ""}` }))]}
							onchange={pickLanHost}
						/>
					</Row>
				{/if}
				<div class="field"><p>{t("sync.lanHelp")}</p>{#if !lanHosts.length}<p role="status">{t("sync.lanNoHosts")}</p>{/if}</div>
			{/if}
			{#if saved && target !== "none"}
				<Row label={t("data.lock")} help={t(status.hasPassphrase ? "sync.hasPassphrase" : "sync.passphraseHelp")}><Button onclick={() => askPassphrase(target)}>{t(status.hasPassphrase ? "sync.changePassphrase" : "sync.usePassphrase")}</Button></Row>
			{:else if target === "folder" && whole}
				<Row label={t("data.lock")} help={t("sync.switchPassphraseHelp")}><Button onclick={() => askPassphrase("folder")}>{t("sync.switchWithPassphrase")}</Button></Row>
			{:else if target === "google_drive" && clientId.trim()}
				<Row label={t("data.lock")} help={t("sync.switchPassphraseHelp")}><Button onclick={() => askPassphrase("google_drive")}>{t("sync.switchWithPassphrase")}</Button></Row>
			{/if}
		</Group>
		{#if saved && target !== "none"}
			<Group>
				<Row label={t("sync.now")} help={status.lastSyncAtMs ? t("sync.last", { time: ago(Number(status.lastSyncAtMs), language()) }) : t("sync.never")}><Button look="primary" disabled={!ready || running} onclick={() => (status!.lastSyncAtMs ? sync() : (asking = true))}>{t(running ? "sync.running" : "sync.start")}</Button></Row>
				{#if pictures.restored}<p class="note">{t("sync.restored", { count: String(pictures.restored) })}</p>{/if}
				{#if pictures.lost}<p role="alert" class="problem">{t("sync.lost", { count: String(pictures.lost) })}</p>{/if}
				{#if status.lastSyncError}<p role="alert" class="problem">{explain({ code: status.lastSyncError })}</p>{/if}
			</Group>
		{/if}
		{#if conflicts.length}
			<Group title={t("sync.conflicts")}>
				{#each conflicts as conflict (conflict.id)}
					<div class="field">
						<p>{t(`sync.${conflict.kind}`, { title: app.story(conflict.storyId)?.title ?? "" })}</p>
						<div class="actions">
							{#if conflict.kind === "auto_fork"}
								<Button onclick={() => resolve(conflict, conflict.originalIsTheirs ? "keep_fork_soft_delete_original" : "keep_original_soft_delete_fork")}>{t("sync.keepMine")}</Button>
								<Button onclick={() => resolve(conflict, conflict.originalIsTheirs ? "keep_original_soft_delete_fork" : "keep_fork_soft_delete_original")}>{t("sync.keepOther")}</Button>
							{/if}
							<Button onclick={() => resolve(conflict, "mark_resolved")}>{t(conflict.kind === "auto_fork" ? "sync.keepBoth" : "sync.fine")}</Button>
						</div>
					</div>
				{/each}
			</Group>
		{/if}
	{/if}
</Section>
{#if locking && status}
	<Dialog title={t(switching ? "sync.switchWithPassphrase" : status.hasPassphrase ? "sync.changePassphrase" : "sync.usePassphrase")} onclose={closeLock}>
		<form onsubmit={async e => (e.preventDefault(), (await configure(switching?.kind ?? target, { ...switching?.more, passphrase })) && closeLock())}>
			<TextField label={t(switching ? "sync.targetPassphrase" : status.hasPassphrase ? "sync.newPassphrase" : "data.lock")} type="password" autocomplete={switching ? "current-password" : "new-password"} bind:value={passphrase} />
			<p>{t(switching ? "sync.switchPassphraseHelp" : "sync.passphraseHelp")}</p>
			<div class="actions end"><Button onclick={closeLock}>{t("common.cancel")}</Button><Button look="primary" type="submit" disabled={!passphrase}>{t("common.save")}</Button></div>
		</form>
	</Dialog>
{/if}
{#if asking}
	<Dialog title={t("sync.first")} onclose={() => (asking = false)}>
		<p>{t("sync.firstBody")}</p>
		<div class="actions end"><Button onclick={() => sync(false)}>{t("sync.join")}</Button><Button look="primary" onclick={() => sync(true)}>{t("sync.begin")}</Button></div>
	</Dialog>
{/if}

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.note {
		padding-bottom: var(--space-12);
	}
	.problem {
		padding-bottom: var(--space-12);
		color: var(--color-danger-text);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
		padding: var(--space-12) 0;
	}
	.folder-pick {
		display: flex;
		align-items: flex-end;
		gap: var(--space-8);
	}
	.folder-pick > :global(label) {
		flex: 1;
		min-width: 0;
	}
	a {
		text-decoration: underline;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.end {
		justify-content: flex-end;
	}
</style>
