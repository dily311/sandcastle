<script lang="ts">
	// 커뮤니티 플러그인 관리 (CLAUDE.md 6-D-8, ADR-012): 옵시디언 스타일 통일 목록 + 플러그인별 설정 페이지 이동
	import { onMount, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { FileArchive, FolderOpen, RefreshCw, Search, Settings2, Trash2 } from "@lucide/svelte";
	import type { PluginPreview, UserPlugin_Serialize as UserPlugin } from "$ipc/bindings";
	import { Badge, Button, EmptyState, IconButton, Input, Switch } from "$shared/ui";
	import { pickFiles, pickFolder, type Filter } from "$shared/ipc/dialog";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { layout } from "$app/layout.svelte";
	import { nav } from "$app/nav.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { admin } from "$features/community/admin.svelte";
	import { proposals, proposalsUi } from "$features/community/proposals.svelte";
	import ConsentDialog from "$features/community/ConsentDialog.svelte";
	import InstallDialog from "$features/community/InstallDialog.svelte";
	import Section from "./Section.svelte";
	import Group from "./Group.svelte";
	import Row from "./Row.svelte";

	const zipFilter = (): Filter => ({ name: $_("settings.communitySec.zipFilter"), extensions: ["zip"] });

	let query = $state("");
	let installing = $state<{ path: string; preview: PluginPreview } | null>(null);
	let installOpen = $state(false);
	let consentFor = $state<UserPlugin | null>(null);
	let consentOpen = $state(false);
	let busy = $state(false);
	let rev = $state(0);
	$effect(() => {
		if (!consentOpen) untrack(() => rev++);
	});

	onMount(() => void plugins.load());
	const on = $derived(plugins.on("community"));
	$effect(() => {
		if (!on) return;
		let stop: (() => void) | undefined;
		let gone = false;
		void admin.watch().then((s) => (gone ? s() : (stop = s)));
		void proposals.watch();
		return () => {
			gone = true;
			stop?.();
		};
	});

	async function pick(kind: "zip" | "folder") {
		const path = kind === "zip" ? ((await pickFiles([zipFilter()], false))[0] ?? null) : await pickFolder();
		if (!path) return;
		const preview = await admin.preview(path);
		if (!preview) return;
		installing = { path, preview };
		installOpen = true;
	}

	async function install() {
		if (!installing) return;
		busy = true;
		try {
			const p = await admin.install(installing.path, installing.preview.hash);
			if (!p) return;
			installOpen = false;
			await admin.load();
			const was = installing.preview.existing;
			toasts.success(was ? (p.enabled ? $_("settings.communitySec.updatedEnabled") : $_("settings.communitySec.updatedDisabled")) : $_("settings.communitySec.installedDisabled"));
		} finally {
			busy = false;
		}
	}

	function toggle(p: UserPlugin, nextOn: boolean) {
		if (!nextOn) return void admin.disable(p.id);
		consentFor = p;
		consentOpen = true;
	}
	async function confirmEnable() {
		if (!consentFor?.manifest) return;
		busy = true;
		try {
			if (await admin.enable(consentFor.id, consentFor.manifest.permissions)) consentOpen = false;
		} finally {
			busy = false;
		}
	}

	async function remove(p: UserPlugin) {
		const ok = await confirmAction({
			title: $_("settings.communitySec.deleteTitle", { values: { name: p.manifest?.name ?? p.id } }),
			message: $_("settings.communitySec.deleteMsg"),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (ok) await admin.uninstall(p.id);
	}

	const needsConsent = (p: UserPlugin) =>
		!p.enabled && p.granted.length > 0 && !!p.manifest && p.manifest.permissions.some((x) => !p.granted.includes(x));

	const filtered = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return admin.list;
		return admin.list.filter((p) => {
			const m = p.manifest;
			return `${p.id} ${m?.name ?? ""} ${m?.description ?? ""} ${m?.author ?? ""}`.toLowerCase().includes(q);
		});
	});
</script>

<Section title={$_("settings.communitySec.title")} lead={$_("settings.communitySec.lead")}>
	<Group>
		<Row label={$_("settings.communitySec.title")} desc={$_("settings.communitySec.enableDesc")} nowrap>
			<Switch checked={on} label={$_("settings.communitySec.title")} hideLabel onchange={(v) => plugins.set("community", v)} />
		</Row>
		{#if on}
			<Row label={$_("settings.communitySec.installZip")} desc={$_("settings.communitySec.installZipDesc")}>
				<Button size="sm" onclick={() => pick("zip")}>{#snippet icon()}<FileArchive />{/snippet}{$_("settings.communitySec.pickZip")}</Button>
			</Row>
			{#if !layout.mobile}
				<Row label={$_("settings.communitySec.installFolder")} desc={$_("settings.communitySec.installFolderDesc")}>
					<Button size="sm" onclick={() => pick("folder")}>{#snippet icon()}<FolderOpen />{/snippet}{$_("settings.communitySec.pickFolder")}</Button>
				</Row>
			{/if}
			<Row label={$_("settings.communitySec.proposals")} desc={$_("settings.communitySec.proposalsDesc")}>
				<Button size="sm" variant="ghost" onclick={() => (proposalsUi.open = true)}>
					{$_("settings.communitySec.viewBtn")}{#if proposals.pending.length > 0}&nbsp;<Badge tone="accent">{proposals.pending.length}</Badge>{/if}
				</Button>
			</Row>
		{/if}
	</Group>

	{#if on}
		<Group title={admin.list.length ? $_("settings.communitySec.installedGroupCount", { values: { count: admin.list.length } }) : $_("settings.communitySec.installedGroup")}>
			{#snippet aside()}
				<IconButton size="sm" label={$_("settings.communitySec.reloadAria")} onclick={() => void admin.load()}>
					<RefreshCw />
				</IconButton>
			{/snippet}

			{#if admin.loaded && admin.list.length === 0}
				<EmptyState title={$_("settings.communitySec.emptyTitle")} description={$_("settings.communitySec.emptyDesc")} />
			{:else}
				<div class="search-bar">
					<Input
						bind:value={query}
						type="search"
						placeholder={$_("settings.communitySec.searchPlaceholder")}
						aria-label={$_("settings.communitySec.searchPlaceholder")}
					>
						{#snippet leading()}<Search />{/snippet}
					</Input>
				</div>
				{#each filtered as p (p.id)}
					{@const m = p.manifest}
					{@const metaParts = m ? [`v${m.version}`, m.author ? $_("settings.communitySec.authorLabel", { values: { author: m.author } }) : ""].filter(Boolean).join(" · ") : ""}
					<Row
						label={m ? `${m.name} (${metaParts})` : p.id}
						desc={m ? m.description || $_("settings.communitySec.noDesc") : $_("settings.communitySec.unreadable", { values: { id: p.id } })}
						nowrap
					>
						{#if p.error}<Badge tone="danger">{$_("settings.communitySec.errBadge")}</Badge>{/if}
						{#if p.codeChanged}<Badge tone="danger">{$_("settings.communitySec.codeChangedBadge")}</Badge>{/if}
						{#if needsConsent(p)}<Badge tone="warning">{$_("settings.communitySec.needsConsentBadge")}</Badge>{/if}
						{#if p.enabled && p.processMode === "fix"}<Badge tone="accent">{$_("settings.communitySec.autoFixBadge")}</Badge>{/if}
						{#if p.enabled && p.aiAuto}<Badge tone="warning">{$_("settings.communitySec.autoAiBadge")}</Badge>{/if}
						<IconButton
							size="sm"
							label="{m?.name ?? p.id} {$_('nav.settings')}"
							onclick={() => nav.go({ page: "settings", tab: "community", edit: p.id })}
						>
							<Settings2 />
						</IconButton>
						<IconButton
							size="sm"
							variant="danger"
							label={$_("settings.more.deleteNamed", { values: { name: m?.name ?? p.id } })}
							onclick={() => void remove(p)}
						>
							<Trash2 />
						</IconButton>
						{#key `${p.id}:${p.enabled}:${rev}`}
							<Switch
								checked={p.enabled}
								label={$_("settings.communitySec.enableAria", { values: { name: m?.name ?? p.id } })}
								hideLabel
								disabled={!m}
								onchange={(v) => toggle(p, v)}
							/>
						{/key}
					</Row>
				{:else}
					<p class="no-match">{$_("settings.communitySec.noSearchMatch")}</p>
				{/each}
			{/if}
		</Group>
	{/if}
</Section>

<InstallDialog bind:open={installOpen} target={installing} {busy} oninstall={install} />
<ConsentDialog bind:open={consentOpen} plugin={consentFor} {busy} onconfirm={confirmEnable} />

<style>
	.search-bar {
		padding: var(--space-4) 0 var(--space-2);
	}
	.no-match {
		margin: 0;
		padding: var(--space-4) 0;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
</style>
