<script lang="ts">
	// 폰 SNS 컨텍스트 (5-M-12, ADR-040 추가): 오른쪽 패널 "컨텍스트·프리셋" 탭 — SNS 프리셋 고르기·편집(응답 몫·컨텍스트 크기 등)과
	// 새로고침이 보낼 내용(실제 조립 결과). 미리 보기는 AI를 부르지 않는다
	import { onMount, untrack } from "svelte";
	import { _ } from "svelte-i18n";
	import { RefreshCw } from "@lucide/svelte";
	import { Button, IconButton, Select, Spinner } from "$shared/ui";
	import { JSON_FILES, pickFiles, saveTo } from "$shared/ipc/dialog";
	import { toasts } from "$shared/stores/toast.svelte";
	import { call, commands } from "$shared/ipc/client";
	import type { SnsPreview } from "$ipc/bindings";
	import { library } from "$features/character/library.svelte";
	import PresetInline from "$features/settings/PresetInline.svelte";
	import UtilMacroNote from "$features/character/UtilMacroNote.svelte";
	import { current, ensureLoaded, save } from "$features/settings/pluginSettingForm.svelte";
	import { snsFeed, type SnsAppId } from "./feed.svelte";

	let { app }: { app?: SnsAppId } = $props();
	const activeApp = $derived<SnsAppId>(app ?? snsFeed.app);

	/** 기본 SNS 프리셋 (migration 126) */
	const DEFAULT_PRESET = "sns";
	onMount(ensureLoaded);
	const plug = $derived(current());
	const presetId = $derived(plug?.sns?.presetId || DEFAULT_PRESET);
	const options = $derived(library.presets.map((p) => ({ value: p.id, label: p.name })));

	let preview = $state<SnsPreview | null>(null);
	let loading = $state(false);
	let failed = $state("");
	let previewToken = 0;
	async function load(a = activeApp, o = snsFeed.owner) {
		if (!o) return;
		const token = ++previewToken;
		loading = true;
		failed = "";
		try {
			const res = await call(commands.snsPreview(a, o.kind, o.id, o.host ?? null), { source: "sns", silent: true });
			if (previewToken !== token) return;
			preview = res;
		} catch (e) {
			if (previewToken !== token) return;
			preview = null;
			failed = e instanceof Error ? e.message : String(e);
		} finally {
			if (previewToken === token) loading = false;
		}
	}
	// 이 피드 하나 내보내기·불러오기 (M48-11): 게시물·댓글·반응, 그림은 파일째
	let moving = $state(false);
	async function exportFeed() {
		const o = snsFeed.owner;
		if (!o) return;
		moving = true;
		try {
			const n = await saveTo(`${activeApp}-feed.json`, [JSON_FILES], (path) => call(commands.exportSnsFeed(path, activeApp, o.kind, o.id, o.host ?? null), { source: "sns" }));
			if (n !== null) toasts.success($_("phoneData.feedExported", { values: { count: n } }));
		} finally {
			moving = false;
		}
	}
	async function importFeed() {
		const o = snsFeed.owner;
		const [path] = await pickFiles([JSON_FILES], false);
		if (!o || !path) return;
		moving = true;
		try {
			const n = await call(commands.importSnsFeed(path, activeApp, o.kind, o.id, o.host ?? null), { source: "sns" });
			toasts.success($_("phoneData.feedImported", { values: { count: n } }));
			if (snsFeed.app === activeApp) await snsFeed.load(o, activeApp);
		} finally {
			moving = false;
		}
	}

	// 앱·주인·프리셋이 바뀌면 다시 (AI 호출 없음, untrack으로 내부 상태 읽기/쓰기 루프 차단)
	$effect(() => {
		const a = activeApp;
		const kind = snsFeed.owner?.kind;
		const id = snsFeed.owner?.id;
		void presetId;
		if (!kind || !id) return;
		untrack(() => {
			void load(a, { kind, id });
		});
	});
</script>

<div class="panel-body preset-edit">
	<section>
		<h4>{$_("phoneSns.presetHeading")}</h4>
		<Select value={presetId} {options} aria-label={$_("phoneSns.presetHeading")} onchange={(e) => save("sns", { presetId: e.currentTarget.value === DEFAULT_PRESET ? null : e.currentTarget.value })} />
		<UtilMacroNote {presetId} macro="sns_rules" />
		<UtilMacroNote {presetId} macro="sns_accounts" />
	</section>

	<section>
		<h4 class="row">
			<span>{$_("phoneSns.sendHeading")}</span>
			<IconButton size="sm" label={$_("phoneSns.reloadPreview")} disabled={loading} onclick={() => void load()}><RefreshCw /></IconButton>
		</h4>
		{#if loading && !preview}
			<Spinner />
		{:else if failed}
			<p class="err">{failed}</p>
		{:else if preview}
			<p class="meta">{$_("phoneSns.previewMeta", { values: { tokens: preview.tokens, max: preview.maxTokens ?? "—" } })}</p>
			{#each preview.messages as m, i (i)}
				<details class="msg">
					<summary><b>{m.role}</b>{#if m.source}<span>{m.source}</span>{/if}<small>{m.content.length}</small></summary>
					<pre>{m.content}</pre>
				</details>
			{/each}
		{/if}
	</section>

	<PresetInline {presetId} onsaved={() => void load()} />

	{#if snsFeed.owner}
		<section>
			<h4>{$_("phoneData.heading")}</h4>
			<div class="btns">
				<Button size="sm" variant="secondary" disabled={moving} onclick={() => void exportFeed()}>{$_("phoneData.feedExport")}</Button>
				<Button size="sm" variant="secondary" disabled={moving} onclick={() => void importFeed()}>{$_("phoneData.feedImport")}</Button>
			</div>
		</section>
	{/if}
</div>

<style>
	.panel-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-3) var(--space-4) var(--space-4);
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	h4 {
		margin: 0;
		font-size: var(--text-sm);
	}
	.btns {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.meta,
	.err {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.err {
		color: var(--danger);
	}
	.msg {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		font-size: var(--text-xs);
	}
	.msg summary {
		display: flex;
		gap: var(--space-2);
		align-items: baseline;
		padding: var(--space-1) var(--space-2);
		cursor: pointer;
	}
	.msg summary span {
		color: var(--text-muted);
	}
	.msg summary small {
		margin-left: auto;
		color: var(--text-faint);
	}
	.msg pre {
		margin: 0;
		max-height: 40vh;
		overflow: auto;
		padding: var(--space-2);
		border-top: 1px solid var(--border);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.preset-edit :global(.sliders) {
		grid-template-columns: minmax(0, 1fr);
	}
	.preset-edit :global(.row:not(.stacked)) {
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
