<script lang="ts">
	import type { BackupManifestV1_Serialize as Manifest } from "$/lib/bindings";
	import { pick, saveWritten, stage } from "$/app/files";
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
	import TrashGroup from "./TrashGroup.svelte";

	const app = useApp();
	const { commands } = app;
	let busy = $state<"export" | "read" | "restore" | "archive" | null>(null);
	let passphrase = $state("");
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
	const backup = () =>
		work("export", "data.backupFailed", async () => {
			const name = `sandcastle-${stamp()}.scbackup`;
			const path = await commands.fileOutV1(name);
			const { blobsLost, usedPercent } = await commands.backupExportV1({ destPath: path, passphrase: passphrase || null });
			await saveWritten(commands, path, name, "application/octet-stream");
			if (blobsLost) showInfo(t("data.lost", { count: String(blobsLost) }));
			if (usedPercent >= 80) showInfo(t("data.filling", { percent: String(usedPercent) }));
			passphrase = "";
		});
	const archive = () =>
		work("archive", "error.export", async () => {
			const name = `sillytavern-${stamp()}.zip`;
			const path = await commands.fileOutV1(name);
			await commands.tavernExportArchiveV1({ destPath: path, personId: null });
			await saveWritten(commands, path, name, "application/zip");
		});
	const choose = () =>
		work("read", "data.readFailed", async () => {
			const [file] = await pick(".scbackup", false);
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

<Section title={t("settings.data")} lead={t("settings.dataLead")}>
	<Group title={t("data.backup")}>
		<Row label={t("data.save")} help={t("data.saveHelp")}><Button disabled={busy !== null} onclick={backup}>{t(busy === "export" ? "data.working" : "data.saveNow")}</Button></Row>
		<Row label={t("data.lock")} help={t("data.lockHelp")}><TextField bare type="password" autocomplete="new-password" label={t("data.lock")} bind:value={passphrase} /></Row>
		<Row label={t("data.restore")} help={t("data.restoreHelp")}><Button disabled={busy !== null} onclick={choose}>{t(busy === "read" ? "data.working" : "data.pick")}</Button></Row>
	</Group>
	<Group>
		<Row label={t("data.archive")} help={t("data.archiveHelp")}><Button disabled={busy !== null} onclick={archive}>{t(busy === "archive" ? "data.working" : "menu.export")}</Button></Row>
	</Group>
	<Group title={t("trash.title")}>
		{#if app.settings}<Row label={t("trash.permanent")} help={t("trash.permanentHelp")}><Switch label={t("trash.permanent")} checked={app.settings.deletePermanently} onchange={deletePermanently => app.change({ deletePermanently })} /></Row>{/if}
		<TrashGroup />
	</Group>
	<Group title={t("data.danger")}>
		<Row label={t("data.reset")} help={t("data.resetHelp")}><Button look="danger" onclick={() => ((typed = ""), (resetting = true))}>{t("data.reset")}</Button></Row>
	</Group>
</Section>

{#if found}
	<Dialog title={t("data.restore")} onclose={() => (found = null)}>
		<p>{found.name}</p>
		{#if found.manifest}
			{@const m = found.manifest}
			<p>{t("data.holds", { date: new Date(Number(m.exportedAtMs)).toLocaleString(language(), { dateStyle: "long", timeStyle: "short" }), stories: String(m.storiesCount), people: String(m.peopleCount), events: String(m.eventsCount) })}</p>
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
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
	}
</style>
