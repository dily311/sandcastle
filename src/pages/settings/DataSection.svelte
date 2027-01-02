<script lang="ts">
	import { displayDate } from "$/ui/time";
	import { accepts, drop } from "$/app/drop";
	import { ACCEPT } from "$/app/imports.svelte";
	import type { BackupManifestV1_Serialize as Manifest } from "$/lib/bindings";
	import { pick, saveWritten, stage } from "$/app/files";
	import { TRASH } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError, showInfo } from "$/ui/notices.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";
	import Section from "./Section.svelte";
	import TrashPage from "./TrashPage.svelte";

	let { item }: { item?: string } = $props();
	const app = useApp();
	const { commands } = app;
	let busy = $state<"export" | "read" | "restore" | "archive" | null>(null);
	let passphrase = $state("");
	/** Asked for a passphrase before anything is written. */
	let saving = $state(false);
	/** A backup that was picked, before anything is restored. */
	let found = $state<{ path: string; name: string; manifest: Manifest | null; passphrase: string } | null>(null);
	let mode = $state<"merge" | "replace">("merge");
	let resetting = $state(false);
	let typed = $state("");
	const stamp = () => new Date().toISOString().slice(0, 16).replace(/[-:T]/g, "");

	async function work(kind: NonNullable<typeof busy>, title: Parameters<typeof t>[0], run: () => Promise<unknown>) {
		if (busy) return;
		busy = kind;
		try {
			await run();
		} catch (error) {
			showError(t(title), error);
		}
		busy = null;
	}
	const backup = (secret: string | null) => {
		saving = false;
		return work("export", "data.backupFailed", async () => {
			const name = `sandcastle-${stamp()}.scbackup`;
			const path = await commands.fileOutV1(name);
			const { blobsLost, usedPercent } = await commands.backupExportV1({ destPath: path, passphrase: secret });
			await saveWritten(commands, path, name, "application/octet-stream", Boolean(app.transport.remote));
			if (blobsLost) showInfo(t("data.lost", { count: String(blobsLost) }));
			if (usedPercent >= 80) showInfo(t("data.filling", { percent: String(usedPercent) }));
		});
	};
	const archive = () =>
		work("archive", "error.export", async () => {
			const name = `sillytavern-${stamp()}.zip`;
			const path = await commands.fileOutV1(name);
			await commands.tavernExportArchiveV1({ destPath: path, personId: null });
			await saveWritten(commands, path, name, "application/zip", Boolean(app.transport.remote));
		});
	const BACKUP = ".scbackup";
	/** One place for a backup and for what comes from another app. */
	const take = (files: File[]) => {
		const backup = files.find(file => accepts(BACKUP, file));
		return backup ? choose([backup]) : app.imports.run(false, files);
	};
	const choose = (given?: File[]) =>
		work("read", "data.readFailed", async () => {
			const [file] = given ?? (await pick(BACKUP, false));
			if (!file) return;
			found = { path: await stage(commands, file), name: file.name, manifest: null, passphrase: "" };
			await look().catch(() => {}); // It may be locked. The dialog asks for the passphrase.
		});
	async function look() {
		if (found) found.manifest = await commands.backupInspectV1({ sourcePath: found.path, passphrase: found.passphrase || null });
	}
	const restore = () =>
		work("restore", "data.restoreFailed", async () => {
			const { path, passphrase: secret } = found!;
			const done = await commands.backupRestoreV1({ sourcePath: path, passphrase: secret || null, mode, confirmReplace: mode === "replace" });
			found = null;
			await app.load();
			showInfo(t("data.restored", { stories: String(done.storiesRestored), people: String(done.peopleRestored) }));
		});
	const reset = () => work("restore", "data.resetFailed", () => commands.dataResetAllV1(true));
</script>

{#if item === TRASH}
	<TrashPage />
{:else}
	<Section title={t("settings.data")} drop={drop(`${BACKUP},${ACCEPT}`, take, { over: "[data-region=main]" })}>
		<Group title={t("data.backup")}>
			<Row label={t("data.save")} help={t("data.saveHelp")}><Button disabled={busy !== null} onclick={() => ((passphrase = ""), (saving = true))}>{t(busy === "export" ? "data.working" : "data.saveNow")}</Button></Row>
			<Row label={t("data.restore")} help={t("data.restoreHelp")}><Button disabled={busy !== null} onclick={() => choose()}>{t(busy === "read" ? "data.working" : "data.pick")}</Button></Row>
		</Group>
		<Group>
			<Row label={t("tavern.import")} help={t("tavern.importHelp")}><Button disabled={app.imports.now !== null} onclick={() => app.imports.run()}>{t(app.imports.now ? "people.importing" : "data.pick")}</Button></Row>
			<Row label={t("data.archive")} help={t("data.archiveHelp")}><Button disabled={busy !== null} onclick={archive}>{t(busy === "archive" ? "data.working" : "menu.export")}</Button></Row>
		</Group>
		<Group title={t("trash.title")}>
			{#if app.settings}<Row label={t("trash.permanent")} help={t("trash.permanentHelp")}><Switch label={t("trash.permanent")} checked={app.settings.deletePermanently} onchange={deletePermanently => app.change({ deletePermanently })} /></Row>{/if}
			<Row label={t("trash.title")} help={t("trash.help")}><Button aria-label={t("settings.manageOf", { name: t("trash.title") })} onclick={() => app.router.go({ page: "settings", tab: "data", item: TRASH })}>{t("side.manage")}</Button></Row>
		</Group>
		<Group title={t("data.danger")}>
			<Row label={t("data.reset")} help={t("data.resetHelp")}><Button look="danger" onclick={() => ((typed = ""), (resetting = true))}>{t("data.reset")}</Button></Row>
		</Group>
	</Section>
{/if}

{#if saving}
	<Dialog title={t("data.lockAsk")} onclose={() => (saving = false)}>
		<form onsubmit={e => (e.preventDefault(), void (passphrase && backup(passphrase)))}>
			<TextField label={t("data.lock")} type="password" autocomplete="new-password" bind:value={passphrase} />
			<p>{t("data.lockHelp")}</p>
			<div class="actions"><Button onclick={() => backup(null)}>{t("data.saveOpen")}</Button><Button look="primary" type="submit" disabled={!passphrase}>{t("data.saveLocked")}</Button></div>
		</form>
	</Dialog>
{/if}

{#if found}
	<Dialog title={t("data.restore")} onclose={() => (found = null)}>
		<p>{found.name}</p>
		{#if found.manifest}
			{@const m = found.manifest}
			<p>{t("data.holds", { date: displayDate(Number(m.exportedAtMs), language(), { dateStyle: "long", timeStyle: "short" }), stories: String(m.storiesCount), people: String(m.peopleCount), events: String(m.eventsCount) })}</p>
			<RadioGroup label={t("data.how")} value={mode} options={[{ value: "merge", label: t("data.merge") }, { value: "replace", label: t("data.replace") }]} onchange={value => (mode = value)} />
			<p>{t(mode === "merge" ? "data.mergeHelp" : "data.replaceHelp")}</p>
			<div class="actions"><Button onclick={() => (found = null)}>{t("common.cancel")}</Button><Button look={mode === "replace" ? "danger" : "primary"} disabled={busy !== null} onclick={restore}>{t(busy === "restore" ? "data.working" : "data.restoreNow")}</Button></div>
		{:else}
			<form onsubmit={e => (e.preventDefault(), void work("read", "data.readFailed", look))}>
				<TextField label={t("data.lock")} type="password" autocomplete="off" bind:value={found.passphrase} />
				<Button look="primary" type="submit" disabled={busy !== null}>{t("data.open")}</Button>
			</form>
		{/if}
	</Dialog>
{/if}
{#if resetting}
	<Dialog title={t("data.reset")} onclose={() => (resetting = false)}>
		<p>{t("data.resetBody")}</p>
		<TextField label={t("data.resetType", { word: t("data.resetWord") })} bind:value={typed} />
		<div class="actions"><Button onclick={() => (resetting = false)}>{t("common.cancel")}</Button><Button look="danger" disabled={typed.trim() !== t("data.resetWord") || busy !== null} onclick={reset}>{t("data.reset")}</Button></div>
	</Dialog>
{/if}

<style>
	p {
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-8);
	}
</style>
