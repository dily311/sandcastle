<script lang="ts">
	import { isChatProfile } from "$features/settings/providers";
	import { _ } from "svelte-i18n";
	// 게임 패널의 공통 탭 (대화·폰과 같은 자리): 대화 설정 / 컨텍스트·프리셋 / 분기
	// 게임은 대화방 대신 '세션(플레이 기록)' 단위라서 설정·분기도 세션에 붙는다.
	import { Bookmark, BookmarkPlus, CornerDownRight, GitBranch, MessageSquare, Pencil, Play, Plus, Trash2, UserCog } from "@lucide/svelte";
	import type { ContextUsage, GamePlayerSessions_Serialize as Session, GameSave_Serialize as Save, GameSessionOptions_Serialize as Options, ModelPriceInfo, TurnPoint } from "$ipc/bindings";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { gameStore } from "../runtime/gameStore.svelte";
	import { games } from "../game.svelte";
	import { Button, ExportSplit, IconButton, Select, ProfilePicker, type ProfileOption } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { panel } from "$app/panel.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { saveTo } from "$shared/ipc/dialog";
	import { beginStProgress, endStProgress, stepStProgress } from "$app/syncProgress.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { relative } from "$shared/time";
	import { library } from "$features/character/library.svelte";
	import ContextMeter from "$features/character/ContextMeter.svelte";
	import OptionLock from "$features/character/OptionLock.svelte";
	import PresetInline from "$features/settings/PresetInline.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { runtimeStore } from "../runtime/runtimeStore.svelte";
	import { formatGameTime } from "./playUtils";
	import { screenForSession, screensFor } from "./screens";
	import { sessionScreen } from "./sessionScreen.svelte";

	let { gameId, sessionId }: { gameId: string; sessionId: string } = $props();
	const src = { source: "game" };

	$effect(() => {
		if (!library.loaded) void library.load();
	});

	// ---- 대화 설정: 세션의 API · 모델 · 프리셋 · 플레이어 (ChatPanel과 동일한 자물쇠·바로가기 구성) ----
	let options = $state<Options | null>(null);
	async function loadOptions() {
		options = await call(commands.getGameSessionOptions(sessionId), { ...src, silent: true }).catch(() => null);
	}
	$effect(() => {
		void sessionId;
		void loadOptions();
	});
	const DEFAULT = "";
	// 화면 (4-B-3): 이 게임이 쓰는 기능을 모두 그리는 화면만. 하나뿐이면 고를 것이 없어 숨김
	const gameCaps = $derived(games.caps(gameId));
	const screenOptions = $derived(screensFor(gameCaps).map((s) => ({ value: s.id, label: $_(s.labelKey) })));
	const currentScreen = $derived(screenForSession(sessionScreen.chosen, games.game(gameId)?.templateId, gameCaps).id);
	function pickScreen(id: string) {
		const fallback = screenForSession(null, games.game(gameId)?.templateId, gameCaps).id;
		void sessionScreen.set(sessionId, id === fallback ? null : id);
	}
	const apiOptions = $derived([{ value: DEFAULT, label: $_("gamePlayExtra.appDefault") }, ...library.apis.filter(isChatProfile).map((a) => ({ value: a.id, label: `${a.name} · ${a.model}` }))]);
	const presetOptions = $derived([{ value: DEFAULT, label: $_("gamePlayExtra.appDefault") }, ...library.presets.map((p) => ({ value: p.id, label: p.name }))]);
	const personaOptions = $derived<ProfileOption[]>(library.personas.map((p) => ({ id: p.id, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description })));
	async function setOption(p: Partial<{ apiProfileId: string; promptPresetId: string; playerId: string }>, model?: string | null) {
		if (!options) return;
		const next = { ...options, ...p };
		// 모델은 API에 딸린 이름: API가 바뀌면 백엔드가 초기화한다 (ADR-020). 모델을 안 바꾸는 저장은 지금 모델을 그대로 보냄
		const nextModel = model !== undefined ? model : (options.model ?? null);
		await call(commands.setGameSessionOptions(sessionId, next.apiProfileId || null, next.promptPresetId || null, p.playerId ?? null, nextModel), src);
		const apiChanged = (p.apiProfileId ?? options.apiProfileId ?? "") !== (options.apiProfileId ?? "") && !!options.apiProfileId;
		options = { ...next, apiProfileId: next.apiProfileId || null, promptPresetId: next.promptPresetId || null, model: apiChanged ? null : nextModel };
		void loadUsage();
	}
	const lockedApi = $derived(!!options?.apiProfileId);
	const lockedModel = $derived(!!options?.model);
	const lockedPreset = $derived(!!options?.promptPresetId);
	// 이 플레이가 쓰는 API 프로필 (정한 것, 없으면 앱 기본값) — 모델 고르기가 그 프로필의 목록을 보여준다
	const effectiveApi = $derived(library.apis.find((a) => isChatProfile(a) && a.id === (options?.apiProfileId || appSetting.value?.selectedApiProfile || "")));
	// 백엔드 game_model과 같은 규칙: 앱 기본 API를 따라가거나 같은 API를 정했으면 앱에서 고른 모델
	const followsAppModel = $derived(!lockedApi || options?.apiProfileId === appSetting.value?.selectedApiProfile);
	const shownModel = $derived(options?.model || (followsAppModel ? appSetting.value?.selectedModel : null) || null);
	const shownPreset = $derived(options?.promptPresetId || appSetting.value?.selectedPreset || null);
	const activeModel = $derived(shownModel || effectiveApi?.model || null);
	let modelPrice = $state<ModelPriceInfo | null | undefined>(undefined);
	let priceSeq = 0;
	$effect(() => {
		const m = activeModel;
		const seq = ++priceSeq;
		if (!m) {
			modelPrice = null;
			return;
		}
		modelPrice = undefined;
		void call(commands.getModelPrice(m), { source: "budget", silent: true })
			.then((p) => {
				if (seq === priceSeq) modelPrice = p;
			})
			.catch(() => {
				if (seq === priceSeq) modelPrice = null;
			});
	});
	function toggleApi() {
		if (lockedApi) void setOption({ apiProfileId: "" }, null);
		else if (effectiveApi) void setOption({ apiProfileId: effectiveApi.id });
	}
	function toggleModel() {
		if (lockedModel) void setOption({}, null);
		else if (shownModel) {
			if (!lockedApi && effectiveApi) void setOption({ apiProfileId: effectiveApi.id }, shownModel);
			else void setOption({}, shownModel);
		}
	}
	function togglePreset() {
		if (lockedPreset) void setOption({ promptPresetId: "" });
		else if (shownPreset) void setOption({ promptPresetId: shownPreset });
	}
	function pickApi(id: string) {
		if (!lockedApi) return void appSetting.update({ selectedApiProfile: id || null });
		void setOption({ apiProfileId: id });
	}
	/** 모델을 고르면: 풀린 상태면 전역 모델을 바꾸고, 잠긴 상태면 이 플레이에 저장 (API가 안 잡혀 있으면 함께 고정) */
	function pickModel(model: string | null) {
		if (!lockedModel && !lockedApi) return void appSetting.update({ selectedModel: model });
		if (!options?.apiProfileId && effectiveApi) return void setOption({ apiProfileId: effectiveApi.id }, model);
		return void setOption({}, model);
	}
	function pickPreset(id: string) {
		if (!lockedPreset) return void appSetting.update({ selectedPreset: id || "default" });
		void setOption({ promptPresetId: id });
	}

	let exporting = $state(false);
	const gameFormats = $derived([{ id: "jsonl" as const, label: `${$_("gameUi.stChatFile")} (.jsonl)`, desc: $_("uiPolish.exportJsonlDesc") }]);
	let copyingToChat = $state(false);
	async function exportSessionJsonl() {
		if (exporting) return;
		const title = `${gameStore.project?.title ?? "game"} - ${runtimeStore.currentScene?.name ?? $_("gameUi.startScene")}`;
		exporting = true;
		let started = false;
		try {
			const n = await saveTo(
				`${title}.jsonl`,
				[{ name: $_("gameUi.stChatFile"), extensions: ["jsonl"] }],
				(path) => call(commands.exportGameSession(sessionId, path), src),
				{
					onSaveStart: () => {
						started = true;
						beginStProgress({ kind: "export", initialPhase: "chats", delayToastMs: 150 });
					},
					onDeliverStart: () => stepStProgress({ kind: "export", phase: "finishing", current: null, total: null }),
				},
			);
			if (started) {
				endStProgress();
				started = false;
			}
			if (n != null) toasts.success($_("gameUi.exportedMsgsToast", { values: { count: n } }));
		} finally {
			if (started) endStProgress();
			exporting = false;
		}
	}
	async function copySessionToChat() {
		if (copyingToChat) return;
		copyingToChat = true;
		try {
			const r = await call(commands.copyGameToCharacter(gameId, sessionId), src);
			await library.load();
			const convId = r.conversation?.id;
			toasts.show({
				tone: "success",
				message: convId ? $_("gameUi.copiedChatToast", { values: { name: r.character.name } }) : $_("gameUi.copiedCharBookToast", { values: { name: r.character.name } }),
				action: { label: $_("gameUi.openBtn"), run: () => nav.go({ page: "character", charId: r.character.id, convId }) },
			});
		} finally {
			copyingToChat = false;
		}
	}
	async function removeCurrentSession() {
		const ok = await confirmAction({
			title: $_("gameUi.deleteSessionTitle"),
			message: $_("gameUi.deleteSessionMsg", { values: { when: $_("gamePlayExtra.currentBadge") } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		await games.removeSession(sessionId);
		void nav.replace({ page: "game", gameId });
	}

	// ---- 컨텍스트: 이번에 앱을 켠 뒤 마지막으로 보낸 프롬프트 ----
	let usage = $state<ContextUsage | null>(null);
	async function loadUsage() {
		usage = await call(commands.gameContextUsage(sessionId), { ...src, silent: true }).catch(() => null);
	}
	$effect(() => {
		void sessionId;
		void options?.apiProfileId;
		void appSetting.value?.selectedApiProfile;
		void runtimeStore.value; // 한 턴이 끝날 때마다
		void loadUsage();
	});
	const activePresetId = $derived(shownPreset || usage?.presetId || null);

	// ---- 분기: 세션 나무 + 책갈피 ----
	let sessions = $state<Session[]>([]);
	let saves = $state<Save[]>([]);
	/** 이 플레이의 턴 시점들 (최신 → 오래된 순). 아무 시점에서나 갈라질 수 있다 */
	let points = $state<TurnPoint[]>([]);
	async function loadBranches() {
		const [s, v, p] = await Promise.all([
			call(commands.listSessions(), { ...src, silent: true }).catch(() => []),
			call(commands.saveList(), { ...src, silent: true }).catch(() => []),
			call(commands.listTurnPoints(sessionId, 200), { ...src, silent: true }).catch(() => []),
		]);
		sessions = s;
		saves = v;
		points = p;
	}
	$effect(() => {
		void runtimeStore.value; // 한 턴이 끝날 때마다
		if (panel.tab === "branches") void loadBranches();
	});
	const sceneName = (id?: string | null) => (id ? gameStore.scenes?.find((s) => s.id === id)?.name : null) ?? null;
	const placeName = (id?: string | null) => (id ? gameStore.view?.locations.find((l) => l.id === id)?.name : null) ?? null;
	/** 시점에서 갈라지기: 그 턴이 끝난 때로 돌아간 새 플레이를 만든다 (지금 플레이는 그대로) */
	async function forkAt(p: TurnPoint) {
		const ok = await confirmAction({ title: $_("gamePlayExtra.forkTitle"), message: $_("gamePlayExtra.forkMsg", { values: { summary: p.summary } }), confirmLabel: $_("gamePlayExtra.forkBtn") });
		if (!ok) return;
		busy = true;
		try {
			const r = await call(commands.forkAt(sessionId, p.seq, null), src);
			toasts.success($_("gamePlayExtra.forkCreatedToast"));
			void nav.go({ page: "game", gameId, sessionId: r.state.sessionId });
		} finally {
			busy = false;
		}
	}
	interface Node {
		s: Session;
		depth: number;
	}
	/** 지금 세션이 속한 갈래를 맨 위 조상부터 깊이 순으로 */
	const tree = $derived.by((): Node[] => {
		const byId = new Map(sessions.map((s) => [s.id, s]));
		let top = byId.get(sessionId);
		for (let i = 0; top?.parentSessionId && i < 50; i++) top = byId.get(top.parentSessionId) ?? top;
		if (!top) return [];
		const out: Node[] = [];
		const walk = (s: Session, depth: number) => {
			out.push({ s, depth });
			sessions
				.filter((c) => c.parentSessionId === s.id)
				.sort((a, b) => (a.forkedFromSeq ?? 0) - (b.forkedFromSeq ?? 0))
				.forEach((c) => walk(c, depth + 1));
		};
		walk(top, 0);
		return out;
	});
	const savesOf = (id: string) => saves.filter((v) => v.sessionId === id).sort((a, b) => a.slotNumber - b.slotNumber);
	let busy = $state(false);
	async function bookmark() {
		const used = new Set(saves.filter((v) => v.sessionId === sessionId).map((v) => v.slotNumber));
		const slot = Array.from({ length: 20 }, (_, i) => i + 1).find((n) => !used.has(n));
		if (!slot) return toasts.info($_("gamePlayExtra.bookmarkLimitToast"));
		busy = true;
		try {
			await call(commands.saveWrite(slot, {}), src);
			toasts.success($_("gamePlayExtra.bookmarkSavedToast", { values: { slot } }));
			await loadBranches();
		} finally {
			busy = false;
		}
	}
	/** 책갈피에서 이어하기: 그 뒤로 기록이 있으면 새 갈래(세션)가 생김 */
	async function resume(v: Save) {
		busy = true;
		try {
			const r = await call(commands.loadSave(v.sessionId, v.slotNumber, null), src);
			const id = r.state.sessionId;
			if (id !== v.sessionId) toasts.success($_("gamePlayExtra.bookmarkForkToast"));
			void nav.go({ page: "game", gameId, sessionId: id });
		} finally {
			busy = false;
		}
	}
</script>

{#if panel.tab === "settings"}
	<div class="panel-body">
		<section>
			<h4>{$_("gamePlayExtra.thisPlayHeading")}</h4>
			{#if options}
				<div class="row">
					<span>API</span>
					<div class="with-btn">
						<Select value={effectiveApi?.id ?? DEFAULT} options={effectiveApi ? apiOptions.slice(1) : apiOptions} aria-label="API" onchange={(e) => pickApi(e.currentTarget.value)} />
						<IconButton label={$_("chatPanel.openApiSettingsAria")} size="sm" onclick={() => nav.go({ page: "settings", tab: "api" })}><Plus /></IconButton>
						<OptionLock locked={lockedApi} from={$_("chatPanel.fromGlobal")} disabled={!lockedApi && !effectiveApi} onclick={toggleApi} />
					</div>
				</div>
				<div class="row">
					<span>{$_("gamePlayExtra.modelLabel")}</span>
					<div class="with-btn">
						<ModelPicker profile={effectiveApi} value={shownModel} onchange={pickModel} label={$_("gamePlayExtra.modelAria")} />
						<OptionLock locked={lockedModel} from={$_("chatPanel.fromGlobal")} disabled={!lockedModel && !shownModel} onclick={toggleModel} />
					</div>
				</div>
				<div class="row">
					<span>{$_("gamePlayExtra.presetLabel")}</span>
					<div class="with-btn">
						<Select value={shownPreset ?? DEFAULT} options={shownPreset ? presetOptions.slice(1) : presetOptions} aria-label={$_("gamePlayExtra.presetAria")} onchange={(e) => pickPreset(e.currentTarget.value)} />
						<IconButton label={`${$_("chatPanel.quickEditPresetAria")}${usage?.presetName ? ` (${usage.presetName})` : ""}`} size="sm" onclick={() => (panel.tab = "context")}><Pencil /></IconButton>
						<OptionLock locked={lockedPreset} from={$_("chatPanel.fromGlobal")} disabled={!lockedPreset && !shownPreset} onclick={togglePreset} />
					</div>
				</div>
				{#if screenOptions.length > 1}
					<div class="row">
						<span>{$_("gameUi.screenLabel")}</span>
						<Select value={currentScreen} options={screenOptions} aria-label={$_("gameUi.screenLabel")} onchange={(e) => pickScreen(e.currentTarget.value)} />
					</div>
				{/if}
				<div class="row">
					<span>{$_("gamePlayExtra.playerLabel")}</span>
					<div class="with-btn">
						<ProfilePicker label={$_("gamePlayExtra.changePlayerAria")} options={personaOptions} value={options.playerId} onchange={(id) => setOption({ playerId: id })} onmanage={() => nav.go({ page: "persona" })} manageLabel={$_("chatPanel.managePersonaLabel")} />
						<IconButton label={$_("chatPanel.managePersonaLabel")} size="sm" onclick={() => nav.go({ page: "persona" })}><UserCog /></IconButton>
					</div>
				</div>
			{:else}
				<p class="hint">{$_("gamePlayExtra.loading")}</p>
			{/if}
		</section>
		<hr />
		<section>
			<h4>{$_("chatPanel.exportHeading")}</h4>
			<div class="export-acts">
				<!-- 대화 패널과 같은 내보내기 버튼 (M50-5) -->
				<div class:busy={exporting}><ExportSplit formats={gameFormats} storageKey="sc.export.game" onexport={() => void exportSessionJsonl()} /></div>
				<Button size="sm" variant="ghost" loading={copyingToChat} onclick={copySessionToChat}>{#snippet icon()}<MessageSquare />{/snippet}{$_("gameUi.copyToCharBook")}</Button>
			</div>
		</section>
		<hr />
		<section>
			<Button block variant="danger" onclick={removeCurrentSession}>
				{#snippet icon()}<Trash2 />{/snippet}
				{$_("gameUi.deleteSessionTitle")}
			</Button>
		</section>
	</div>
{:else if panel.tab === "context"}
	<div class="panel-body preset-edit">
		<section>
			<h4>{$_("gamePlayExtra.contextHeading")}</h4>
			<ContextMeter {usage} basis="last" model={activeModel} apiFormat={effectiveApi?.formatType ?? null} baseUrl={effectiveApi?.baseUrl ?? null} price={modelPrice} />
		</section>
		<section>
			<h4>{$_("gamePlayExtra.presetLabel")} <span class="faint">{options?.promptPresetId ? $_("gamePlayExtra.presetPickedHere") : $_("gamePlayExtra.appDefault")}</span></h4>
			<Select value={shownPreset ?? DEFAULT} options={shownPreset ? presetOptions.slice(1) : presetOptions} aria-label={$_("gamePlayExtra.presetAria")} onchange={(e) => pickPreset(e.currentTarget.value)} />
		</section>
		<PresetInline presetId={activePresetId} onsaved={loadUsage} model={activeModel} />
	</div>
{:else}
	<div class="panel-body">
		<section>
			<h4>{$_("gamePlayExtra.branchesHeading")} <span class="faint">{$_("gamePlayExtra.playsCount", { values: { count: tree.length } })}</span></h4>
			<Button size="sm" loading={busy} onclick={bookmark}>{#snippet icon()}<BookmarkPlus />{/snippet}{$_("gamePlayExtra.addBookmarkBtn")}</Button>
			<p class="hint">{$_("gamePlayExtra.bookmarkHint")}</p>
			<ul class="tree">
				{#each tree as n (n.s.id)}
					{@const here = n.s.id === sessionId}
					<li style:--depth={n.depth}>
						<div class="sess" class:here>
							<GitBranch />
							<span class="t">
								<b>{n.depth === 0 ? $_("gamePlayExtra.initialPlay") : $_("gamePlayExtra.forkedFrom", { values: { seq: n.s.forkedFromSeq ?? 0 } })}{#if here}<em>{$_("gamePlayExtra.currentBadge")}</em>{/if}</b>
								<small>{$_("gamePlayExtra.sessionMeta", { values: { time: formatGameTime(n.s.gameTime), seq: n.s.headSeq, when: relative(n.s.updatedAt) } })}</small>
							</span>
							{#if !here}<IconButton label={$_("gamePlayExtra.switchPlayAria")} size="sm" onclick={() => nav.go({ page: "game", gameId, sessionId: n.s.id })}><Play /></IconButton>{/if}
						</div>
						{#each savesOf(n.s.id) as v (v.slotNumber)}
							<div class="save">
								<Bookmark />
								<span class="t"><b>{$_("gamePlayExtra.bookmarkSlot", { values: { slot: v.slotNumber } })}{v.name ? ` · ${v.name}` : ""}</b><small>#{v.seq} · {formatGameTime(v.gameTime)} · {relative(v.updatedAt)}</small></span>
								<Button size="sm" variant="ghost" disabled={busy} onclick={() => resume(v)}>{v.seq < n.s.headSeq ? $_("gamePlayExtra.forkHereBtn") : $_("gamePlayExtra.resumeBtn")}</Button>
							</div>
						{/each}
					</li>
				{:else}
					<li class="hint">{$_("gamePlayExtra.loading")}</li>
				{/each}
			</ul>
		</section>
		<section>
			<h4>{$_("gamePlayExtra.pointsHeading")} <span class="faint">{$_("gamePlayExtra.turnsCount", { values: { count: points.length } })}</span></h4>
			<p class="hint">{$_("gamePlayExtra.pointsHint")}</p>
			<ol class="points">
				{#each points as p, i (p.seq)}
					<li class="point" class:now={i === 0}>
						<CornerDownRight />
						<span class="t">
							<b>{p.summary}{#if i === 0}<em>{$_("gamePlayExtra.currentBadge")}</em>{/if}</b>
							<small>#{p.seq} · {formatGameTime(p.gameTime)}{placeName(p.locationId) ? ` · ${placeName(p.locationId)}` : ""}{sceneName(p.sceneId) ? ` · ${sceneName(p.sceneId)}` : ""}</small>
						</span>
						{#if i > 0}<Button size="sm" variant="ghost" disabled={busy} onclick={() => forkAt(p)}>{$_("gamePlayExtra.forkHereBtn")}</Button>{/if}
					</li>
				{:else}
					<li class="hint">{$_("gamePlayExtra.noPointsHint")}</li>
				{/each}
			</ol>
		</section>
	</div>
{/if}

<style>
	.row {
		display: grid;
		grid-template-columns: 64px minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.with-btn {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
		overflow: hidden;
	}
	.with-btn > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	.busy {
		opacity: 0.6;
		pointer-events: none;
	}
	.export-acts {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	hr {
		width: 100%;
		margin: 0;
		border: none;
		border-top: 1px solid var(--border);
	}
	.hint {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.tree {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.tree li {
		margin-left: calc(var(--depth) * 14px);
		padding-left: calc(min(var(--depth), 1) * 10px);
		border-left: calc(min(var(--depth), 1) * 1px) solid var(--border);
	}
	.points {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.point {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: 6px var(--space-2);
		border-radius: var(--radius-sm);
		font-size: var(--text-sm);
	}
	.point.now {
		background: var(--accent-soft);
	}
	.point > :global(svg) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-muted);
	}
	.sess,
	.save {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: 6px var(--space-2);
		border-radius: var(--radius-sm);
		font-size: var(--text-sm);
	}
	.sess.here {
		background: var(--accent-soft);
	}
	.save {
		margin-left: var(--space-4);
	}
	.sess :global(svg),
	.save > :global(svg) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-muted);
	}
	.t {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		line-height: 1.35;
	}
	.t b {
		display: flex;
		gap: 6px;
		font-weight: 600;
	}
	.t em {
		font-style: normal;
		font-size: var(--text-xs);
		color: var(--accent-text);
	}
	.t small {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.preset-edit :global(.sliders) {
		grid-template-columns: minmax(0, 1fr);
	}
	.preset-edit :global(.row:not(.stacked)) {
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
