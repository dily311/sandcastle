<script lang="ts">
	import type { SyncConflictActionV1 as Action, SyncMergeRecordV1_Serialize as Conflict, SyncOAuthStartResultV1 as Login, SyncStatusV1_Serialize as Status, SyncTargetKindV1 as Target } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { explain } from "$/i18n/errors";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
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
	let clientId = $state("");
	let clientSecret = $state("");
	let login = $state.raw<Login | null>(null);
	/** The folder is empty: this device would be the first one there. */
	let asking = $state(false);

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
	async function configure(targetKind: Target, more: { passphrase?: string; clearDriveToken?: boolean } = {}) {
		try {
			status = await commands.syncConfigureV1({ targetKind, folderPath: folder.trim() || null, driveClientId: clientId.trim() || null, driveAccountHint: status?.driveAccountHint, ...more });
			passphrase = "";
			return true;
		} catch (error) {
			showError(t("error.save"), error);
			return false;
		}
	}
	async function sync(allowInitializeRemote = false) {
		asking = false;
		try {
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
	const ready = $derived(status && (status.targetKind === "folder" ? !!status.folderPath : status.targetKind === "google_drive" ? status.hasDriveToken : false) && status.hasPassphrase);
</script>

<Section title={t("settings.sync")} lead={t("settings.syncLead")}>
	{#if status}
		<Group>
			<Row label={t("sync.where")}><RadioGroup label={t("sync.where")} value={status.targetKind} options={(["none", "folder", "google_drive"] as const).map(value => ({ value, label: t(`sync.${value}`) }))} onchange={kind => configure(kind)} /></Row>
			{#if status.targetKind === "folder"}
				<div class="field"><TextField label={t("sync.folderPath")} placeholder={"D:\\Sync\\Sandcastle"} bind:value={folder} onchange={() => configure("folder")} /><p>{t("sync.folderHelp")}</p></div>
			{:else if status.targetKind === "google_drive"}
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
			{/if}
			{#if status.targetKind !== "none"}
				<form class="field" onsubmit={e => (e.preventDefault(), void configure(status!.targetKind, { passphrase }))}>
					<TextField label={t(status.hasPassphrase ? "sync.newPassphrase" : "data.lock")} type="password" autocomplete="new-password" bind:value={passphrase} />
					<p>{t(status.hasPassphrase ? "sync.hasPassphrase" : "sync.passphraseHelp")}</p>
					<div><Button type="submit" disabled={!passphrase}>{t("common.save")}</Button></div>
				</form>
			{/if}
		</Group>
		{#if status.targetKind !== "none"}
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
{#if asking}
	<Dialog title={t("sync.first")} onclose={() => (asking = false)}>
		<p>{t("sync.firstBody")}</p>
		<div class="actions end"><Button onclick={() => sync(false)}>{t("sync.join")}</Button><Button look="primary" onclick={() => sync(true)}>{t("sync.begin")}</Button></div>
	</Dialog>
{/if}

<style>
	p {
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.note {
		padding-bottom: var(--space-3);
	}
	.problem {
		padding-bottom: var(--space-3);
		color: var(--danger);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding: var(--space-3) 0;
		--bg-sunken: var(--bg-main);
	}
	a {
		text-decoration: underline;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.end {
		justify-content: flex-end;
	}
</style>
