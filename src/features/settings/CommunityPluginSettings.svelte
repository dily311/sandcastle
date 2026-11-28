<script lang="ts">
	// 설치된 커뮤니티 플러그인 상세 설정·권한·판·업데이트 관리 페이지
	import { onMount, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { ArrowLeft, FileArchive, FolderOpen, ScrollText, Trash2 } from "@lucide/svelte";
	import type { PluginPreview, UserPlugin_Serialize as UserPlugin } from "$ipc/bindings";
	import { Badge, Button, Segmented, Select, Switch } from "$shared/ui";
	import { pickFiles, pickFolder, type Filter } from "$shared/ipc/dialog";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { layout } from "$app/layout.svelte";
	import { nav } from "$app/nav.svelte";
	import { admin } from "$features/community/admin.svelte";
	import ConsentDialog from "$features/community/ConsentDialog.svelte";
	import InstallDialog from "$features/community/InstallDialog.svelte";
	import LogDialog from "$features/community/LogDialog.svelte";
	import PermissionList from "$features/community/PermissionList.svelte";
	import SettingsForm from "$features/community/SettingsForm.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	let { pluginId }: { pluginId: string } = $props();
	const zipFilter = (): Filter => ({ name: $_("settings.communitySec.zipFilter"), extensions: ["zip"] });

	let installing = $state<{ path: string; preview: PluginPreview } | null>(null);
	let installOpen = $state(false);
	let consentOpen = $state(false);
	let logOpen = $state(false);
	let busy = $state(false);
	let rev = $state(0);

	$effect(() => {
		if (!consentOpen) untrack(() => rev++);
	});

	onMount(() => {
		if (!admin.loaded) void admin.load();
	});

	const plugin = $derived(admin.list.find((p) => p.id === pluginId) ?? null);
	const m = $derived(plugin?.manifest ?? null);
	const needsConsent = (p: UserPlugin) =>
		!p.enabled && p.granted.length > 0 && !!p.manifest && p.manifest.permissions.some((x) => !p.granted.includes(x));
	const has = (p: UserPlugin, perm: string) => !!p.manifest?.permissions.includes(perm);

	function toggle(nextOn: boolean) {
		if (!plugin) return;
		if (!nextOn) return void admin.disable(plugin.id);
		consentOpen = true;
	}

	async function confirmEnable() {
		if (!plugin?.manifest) return;
		busy = true;
		try {
			if (await admin.enable(plugin.id, plugin.manifest.permissions)) consentOpen = false;
		} finally {
			busy = false;
		}
	}

	async function useVersion(dir: string) {
		if (!plugin || dir === plugin.activeDir) return;
		const r = await admin.switchVersion(plugin.id, dir);
		rev++;
		if (r) {
			toasts.success(
				$_("settings.communitySec.switchedVersion", {
					values: { version: r.versions.find((v) => v.dir === dir)?.version ?? dir },
				}),
			);
		}
	}

	async function pickUpdate(kind: "zip" | "folder") {
		if (!plugin) return;
		const path = kind === "zip" ? ((await pickFiles([zipFilter()], false))[0] ?? null) : await pickFolder();
		if (!path) return;
		const preview = await admin.preview(path);
		if (!preview) return;
		if (preview.manifest.id !== plugin.id) {
			toasts.error($_("settings.communitySec.wrongUpdateId", { values: { found: preview.manifest.id, expected: plugin.id } }));
			return;
		}
		installing = { path, preview };
		installOpen = true;
	}

	async function installUpdate() {
		if (!installing) return;
		busy = true;
		try {
			const p = await admin.install(installing.path, installing.preview.hash);
			if (!p) return;
			installOpen = false;
			await admin.load();
			toasts.success(p.enabled ? $_("settings.communitySec.updatedEnabled") : $_("settings.communitySec.updatedDisabled"));
		} finally {
			busy = false;
		}
	}

	async function removePlugin() {
		if (!plugin) return;
		const ok = await confirmAction({
			title: $_("settings.communitySec.deleteTitle", { values: { name: m?.name ?? plugin.id } }),
			message: $_("settings.communitySec.deleteMsg"),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		await admin.uninstall(plugin.id);
		void nav.go({ page: "settings", tab: "community" });
	}
</script>

<Section
	title={m?.name ?? pluginId}
	lead={plugin ? (m ? `${m.description || $_("settings.communitySec.noDesc")} · v${m.version}${m.author ? ` · ${m.author}` : ""}` : $_("settings.communitySec.unreadable", { values: { id: plugin.id } })) : $_("settings.extra.communityNotInstalled")}
>
	{#snippet actions()}
		<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "settings", tab: "community" })}>
			{#snippet icon()}<ArrowLeft />{/snippet}{$_("settings.communitySec.backToList")}
		</Button>
	{/snippet}

	{#if plugin}
		<Group>
			<Row label={$_("settings.communitySec.enableAria", { values: { name: m?.name ?? plugin.id } })} nowrap>
				{#if plugin.error}<Badge tone="danger">{$_("settings.communitySec.errBadge")}</Badge>{/if}
				{#if plugin.codeChanged}<Badge tone="danger">{$_("settings.communitySec.codeChangedBadge")}</Badge>{/if}
				{#if needsConsent(plugin)}<Badge tone="warning">{$_("settings.communitySec.needsConsentBadge")}</Badge>{/if}
				{#key `${plugin.id}:${plugin.enabled}:${rev}`}
					<Switch
						checked={plugin.enabled}
						label={$_("settings.communitySec.enableAria", { values: { name: m?.name ?? plugin.id } })}
						hideLabel
						disabled={!m}
						onchange={toggle}
					/>
				{/key}
			</Row>
			{#if plugin.error}
				<p class="err">{plugin.error}</p>
			{/if}
			{#if plugin.codeChanged}
				<p class="err">{$_("settings.communitySec.codeChangedMsg")}</p>
			{/if}
			{#if plugin.versions.length > 1}
				<Row label={$_("settings.communitySec.activeVersion")}>
					<Select
						value={plugin.activeDir}
						aria-label={$_("settings.communitySec.activeVersion")}
						options={plugin.versions.map((v) => ({
							value: v.dir,
							label: `v${v.version}${v.dir === plugin.activeDir ? $_("settings.communitySec.inUseTag") : ""}${v.error ? $_("settings.communitySec.unreadableTag") : ""}`,
							disabled: !!v.error,
						}))}
						onchange={(e) => void useVersion(e.currentTarget.value)}
					/>
				</Row>
			{/if}
		</Group>

		{#if m?.settings.length}
			<Group title={$_("settings.communitySec.settingsHeading")}>
				<SettingsForm {pluginId} fields={m.settings} />
			</Group>
		{/if}

		{#if m && (has(plugin, "messages.process") || has(plugin, "ai"))}
			<Group title={$_("settings.communitySec.aiCallHeading")}>
				{#if has(plugin, "messages.process")}
					<Row label={$_("settings.communitySec.processModeHeading")} desc={$_("settings.communitySec.processModeHint")}>
						<Segmented
							value={(plugin.processMode === "fix" ? "fix" : "notes") as "notes" | "fix"}
							label={$_("settings.communitySec.processModeAria")}
							options={[
								{ value: "notes", label: $_("settings.communitySec.modeNotes") },
								{ value: "fix", label: $_("settings.communitySec.modeFix") },
							]}
							onchange={(v) => admin.setProcessMode(plugin.id, v)}
						/>
					</Row>
				{/if}
				{#if has(plugin, "ai")}
					<Row label={$_("settings.communitySec.aiAutoLabel")} desc={$_("settings.communitySec.aiAutoDesc")} nowrap>
						{#key plugin.aiAuto}
							<Switch
								checked={plugin.aiAuto}
								label={$_("settings.communitySec.aiAutoLabel")}
								hideLabel
								onchange={(v) => admin.setAiAuto(plugin.id, v)}
							/>
						{/key}
					</Row>
				{/if}
			</Group>
		{/if}

		{#if m}
			<Group title={$_("settings.communitySec.permissions")}>
				<div class="perms">
					<PermissionList
						perms={m.permissions}
						added={needsConsent(plugin) ? m.permissions.filter((x) => !plugin.granted.includes(x)) : []}
					/>
				</div>
			</Group>
		{/if}

		<Group title={$_("settings.communitySec.manageGroup")}>
			<Row label={$_("settings.communitySec.viewLogs")}>
				<Button size="sm" variant="ghost" onclick={() => (logOpen = true)}>{#snippet icon()}<ScrollText />{/snippet}{$_("settings.communitySec.viewLogs")}</Button>
			</Row>
			<Row label={$_("settings.communitySec.updateZip")}>
				<div class="acts">
					<Button size="sm" onclick={() => void pickUpdate("zip")}>{#snippet icon()}<FileArchive />{/snippet}{$_("settings.communitySec.updateZip")}</Button>
					{#if !layout.mobile}
						<Button size="sm" variant="ghost" onclick={() => void pickUpdate("folder")}>{#snippet icon()}<FolderOpen />{/snippet}{$_("settings.communitySec.updateFolder")}</Button>
					{/if}
				</div>
			</Row>
			<Row label={$_("common.delete")}>
				<Button size="sm" variant="danger" onclick={removePlugin}>{#snippet icon()}<Trash2 />{/snippet}{$_("common.delete")}</Button>
			</Row>
		</Group>
	{/if}
</Section>

<InstallDialog bind:open={installOpen} target={installing} {busy} oninstall={installUpdate} />
<ConsentDialog bind:open={consentOpen} plugin={plugin} {busy} onconfirm={confirmEnable} />
{#if plugin}<LogDialog bind:open={logOpen} pluginId={plugin.id} name={m?.name ?? plugin.id} />{/if}

<style>
	.err {
		margin: 0;
		padding: 0 0 var(--space-3);
		color: var(--danger);
		font-size: var(--text-sm);
	}
	.perms {
		padding: var(--space-3) 0;
	}
	.acts {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
</style>
