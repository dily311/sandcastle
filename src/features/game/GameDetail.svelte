<script lang="ts">
	import { _ } from "svelte-i18n";
	import { onMount } from "svelte";
	import { AlertTriangle, ImagePlus, X, ChevronRight, Download, Ellipsis, Gamepad2, MessageSquare, Pencil, Play, Plus, Trash2, Users } from "@lucide/svelte";
	import { Avatar, Badge, Button, ContextMenu, EmptyState, IconButton, ListToolbar, Spinner, type MenuItem } from "$shared/ui";
	import { call, commands } from "$shared/ipc/client";
	import { GAME_FILES, IMAGE_FILES, pickFiles, saveIntoPicked, saveTo } from "$shared/ipc/dialog";
	import { layout } from "$app/layout.svelte";
	import { beginStProgress, endStProgress, stepStProgress } from "$app/syncProgress.svelte";
	import { dropPaths } from "$app/drop.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { absolute, relative } from "$shared/time";
	import { nav } from "$app/nav.svelte";
	import { library } from "$features/character/library.svelte";
	import { newGameSession, startGameSession } from "$features/game/runtime/session";
	import { gameAssetUrl, games, type Issue, type Session } from "./game.svelte";
	import { dataDiagnostics, reportGameError } from "./errors";

	let { gameId }: { gameId: string } = $props();
	let loading = $state(true);
	let failed = $state(false);

	onMount(async () => {
		try {
			await games.open(gameId);
		} catch {
			failed = true;
		} finally {
			loading = false;
		}
	});

	const game = $derived(games.opened?.project.id === gameId ? games.opened : null);
	const view = $derived((game?.view ?? {}) as {
		scenes?: { id: string; name: string | null; sceneKey: string }[];
		characters?: { id: string; name: string; avatar: string | null; description: string | null }[];
	});
	const errors = $derived((game?.diagnostics ?? []).filter((d: Issue) => d.severity === "error"));
	const warnings = $derived((game?.diagnostics ?? []).filter((d: Issue) => d.severity !== "error"));
	const template = $derived(game ? games.template(game.project.templateId) : undefined);
	const cover = $derived(game ? gameAssetUrl(gameId, game.project.coverImage) : null);

	// 커버 바로 바꾸기 (게임 폴더 cover/에 복사)
	async function changeCover(remove = false) {
		let path: string | null = null;
		if (!remove) {
			[path] = await pickFiles([IMAGE_FILES], false);
			if (!path) return;
		}
		await setCover(path);
	}
	async function setCover(path: string | null) {
		const saved = await call(commands.setGameCover(gameId, path), { source: "game" });
		if (games.opened?.project.id === gameId) games.opened.project.coverImage = saved.coverImage;
		const g = games.game(gameId);
		if (g) g.coverImage = saved.coverImage;
	}
	// 끌어다 놓은 그림은 이 게임의 커버로 (커버 버튼과 같은 처리)
	$effect(() => dropPaths({ label: $_("gameUi.dropCoverLabel"), hint: $_("gameUi.dropCoverHint"), multiple: false, onpaths: ([path]) => setCover(path) }));

	let tab = $state<"sessions" | "characters" | "check">("sessions");
	let starting = $state(false);
	let sessionQuery = $state("");
	let sessionSort = $state("recent");
	let charQuery = $state("");
	let charSort = $state("name");
	const SESSION_SORTS = $derived([
		{ value: "recent", label: $_("gameUi.sortRecent") },
		{ value: "turns", label: $_("gameUi.sortTurns") },
		{ value: "oldest", label: $_("gameUi.sortOldest") },
	]);
	const CHAR_SORTS = $derived([
		{ value: "name", label: $_("gameUi.sortName") },
		{ value: "order", label: $_("gameUi.sortOrder") },
	]);
	const filteredSessions = $derived.by(() => {
		const q = sessionQuery.trim().toLowerCase();
		const list = games.sessions.filter((s) => !q || sceneName(s.currentSceneId).toLowerCase().includes(q));
		if (sessionSort === "turns") return [...list].sort((a, b) => b.headSeq - a.headSeq);
		if (sessionSort === "oldest") return [...list].sort((a, b) => a.updatedAt - b.updatedAt);
		return [...list].sort((a, b) => b.updatedAt - a.updatedAt);
	});
	const filteredCharacters = $derived.by(() => {
		const q = charQuery.trim().toLowerCase();
		const list = (view.characters ?? []).filter((c) => !q || c.name.toLowerCase().includes(q) || (c.description ?? "").toLowerCase().includes(q));
		if (charSort === "name") return [...list].sort((a, b) => a.name.localeCompare(b.name, "ko"));
		return list;
	});

	async function startNew() {
		if (errors.length) {
			tab = "check";
			return toasts.error($_("gameUi.dataErrorToast"));
		}
		starting = true;
		try {
			const sid = await newGameSession(gameId);
			nav.go({ page: "game", gameId, sessionId: sid });
		} catch (e) {
			if (dataDiagnostics(e).length) {
				// 열었을 때 이후로 데이터가 바뀌었을 수 있다: 진단을 다시 받아 진단 탭에서 보여준다
				tab = "check";
				await games.open(gameId).catch(() => {});
			}
			reportGameError(e, gameId);
		} finally {
			starting = false;
		}
	}
	async function resume(s: Session) {
		starting = true;
		try {
			await startGameSession(gameId, s.id);
			nav.go({ page: "game", gameId, sessionId: s.id });
		} catch (e) {
			toasts.error($_("gameUi.sessionLoadErr"), String((e as Error)?.message ?? e));
		} finally {
			starting = false;
		}
	}
	async function removeSession(s: Session) {
		if (await confirmAction({ title: $_("gameUi.deleteSessionTitle"), message: $_("gameUi.deleteSessionMsg", { values: { when: relative(s.updatedAt) } }), confirmLabel: $_("common.delete"), danger: true })) await games.removeSession(s.id);
	}
	const sceneName = (id: string | null) => view.scenes?.find((x) => x.id === id)?.name ?? view.scenes?.find((x) => x.id === id)?.sceneKey ?? $_("gameUi.startScene");
	const clock = (sec = 0) => {
		const m = Math.floor(sec / 60);
		return `${Math.floor(m / 60) % 24}:${String(m % 60).padStart(2, "0")}`;
	};

	/** 게임 → "세계" 캐릭터 + 분류된 로어북 (+ 플레이 기록을 "여러 캐릭터" 대화로) (5-F-3). 원본 게임은 그대로 */
	let copying = $state(false);
	async function copyToChat(s: Session | null) {
		if (copying) return;
		copying = true;
		try {
			const r = await call(commands.copyGameToCharacter(gameId, s?.id ?? null), { source: "game" });
			await library.load();
			const convId = r.conversation?.id;
			toasts.show({
				tone: "success",
				message: convId ? $_("gameUi.copiedChatToast", { values: { name: r.character.name } }) : $_("gameUi.copiedCharBookToast", { values: { name: r.character.name } }),
				action: { label: $_("gameUi.openBtn"), run: () => nav.go({ page: "character", charId: r.character.id, convId }) },
			});
		} finally {
			copying = false;
		}
	}

	/** 플레이 기록 → SillyTavern 채팅 (5-E-20-3). 연출 태그는 걷고 선택지는 줄로 */
	async function exportSession(s: Session) {
		const title = `${game?.project.title ?? "game"} - ${sceneName(s.currentSceneId)}`;
		let started = false;
		try {
			const n = await saveTo(
				`${title}.jsonl`,
				[{ name: $_("gameUi.stChatFile"), extensions: ["jsonl"] }],
				(path) => call(commands.exportGameSession(s.id, path), { source: "game" }),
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
		}
	}

	async function copyToCharacter(id: string, name: string) {
		const c = await call(commands.copyGameCharacterToCharacter(id), { source: "game" });
		library.characters = [...library.characters, c];
		toasts.show({ tone: "success", message: $_("gameUi.copiedCharToast", { values: { name } }), action: { label: $_("gameUi.openBtn"), run: () => nav.go({ page: "character", charId: c.id }) } });
	}

	let more = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const moreItems = $derived<MenuItem[]>([
		{ label: $_("gameUi.editBtn"), icon: Pencil, onselect: () => nav.go({ page: "game", gameId, edit: true }) },
		{ label: layout.desktop ? $_("gameUi.exportDownload") : $_("gameUi.exportBtn"), icon: Download, separator: true, onselect: exportGame },
		{ label: $_("gameUi.copyToCharBook"), icon: Users, onselect: () => void copyToChat(null) },
		{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: removeGame },
	]);
	async function exportGame() {
		// Android는 공용 다운로드 폴더에 직접 쓸 수 없어 저장 위치를 고른다
		const path = layout.desktop ? await games.export(gameId) : await saveIntoPicked(`${game?.project.title ?? "game"}.tgame`, [GAME_FILES], (dir) => games.export(gameId, dir));
		if (path) toasts.success(layout.desktop ? $_("gameUi.exportedPathToast", { values: { path } }) : $_("gameUi.exportedToast"));
	}
	async function removeGame() {
		const title = game?.project.title ?? $_("gameUi.gameFallback");
		if (!(await confirmAction({ title: $_("gameUi.deleteTitle"), message: $_("gameUi.deleteMsg", { values: { title } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		await games.remove(gameId);
		void nav.replace({ page: "game" });
	}
	async function revalidate() {
		const issues = await games.validate();
		if (games.opened) games.opened = { ...games.opened, diagnostics: issues };
		toasts.success(issues.length ? $_("gameUi.issuesFound", { values: { count: issues.length } }) : $_("gameUi.noIssues"));
	}
	const tabItems = $derived([
		{ value: "sessions" as const, label: $_("gameUi.tabSessions", { values: { count: games.sessions.length } }) },
		{ value: "characters" as const, label: $_("gameUi.tabCharacters", { values: { count: view.characters?.length ?? 0 } }) },
		{ value: "check" as const, label: $_("gameUi.tabCheck", { values: { count: game?.diagnostics.length ?? 0 } }) },
	]);
</script>

{#if loading}
	<div class="center"><Spinner /></div>
{:else if failed || !game}
	<EmptyState title={$_("gameUi.openErrTitle")} description={$_("gameUi.openErrDesc")}>
		{#snippet action()}<Button onclick={() => nav.replace({ page: "game" })}>{$_("gameUi.toList")}</Button>{/snippet}
	</EmptyState>
{:else}
	<div class="detail">
		<div
			class="banner"
			class:has-cover={!!cover}
			class:no-cover={!cover}
			class:mobile-empty={!cover && layout.narrow}
			style:background-image={cover ? `url("${cover}")` : undefined}
		>
			{#if !layout.narrow}
				<div class="cover-tools" class:on={!cover}>
					<Button size="sm" variant="secondary" onclick={() => changeCover()}>{#snippet icon()}<ImagePlus />{/snippet}{cover ? $_("gameUi.changeCover") : $_("gameUi.addCover")}</Button>
					{#if game.project.coverImage}<Button size="sm" variant="secondary" onclick={() => changeCover(true)}>{#snippet icon()}<X />{/snippet}{$_("gameUi.removeCover")}</Button>{/if}
				</div>
			{/if}
		</div>
		<header class="profile" class:no-cover={!cover}>
			<div class="profile-info">
				<div class="ident">
					<h1>{game.project.title}</h1>
				</div>
				<p class="meta">{template?.name ?? game.project.templateId} · v{game.project.version}</p>
				<div class="cta">
					<Button variant="primary" loading={starting} onclick={() => (games.sessions[0] ? resume(games.sessions[0]) : startNew())}>
						{#snippet icon()}<Play />{/snippet}{games.sessions.length ? $_("gameUi.continuePlay") : $_("gameUi.startPlay")}
					</Button>
					{#if games.sessions.length}<Button size="sm" variant="ghost" disabled={starting} onclick={startNew}>{#snippet icon()}<Plus />{/snippet}{$_("gameUi.newPlay")}</Button>{/if}
					<IconButton
						label={$_("gameUi.moreAria")}
						size="sm"
						onclick={(e) => {
							const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
							more = { x: r.right, y: r.bottom + 4, align: "end" };
						}}><Ellipsis /></IconButton
					>
				</div>
			</div>
		</header>
		<ContextMenu at={more} items={moreItems} label={$_("gameUi.menuAria")} onclose={() => (more = null)} />

		{#if game.project.description || errors.length}
			<div class="lead">
				{#if game.project.description}<p class="intro">{game.project.description}</p>{/if}
				{#if errors.length}
					<button class="alert" onclick={() => (tab = "check")}><AlertTriangle />{$_("gameUi.errorBanner", { values: { count: errors.length } })}<ChevronRight /></button>
				{/if}
			</div>
		{/if}

		<div
			class="tabs"
			role="tablist"
			aria-label={$_("gameUi.tabsAria")}
			tabindex="-1"
			onkeydown={(e) => {
				if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
				e.preventDefault();
				const i = tabItems.findIndex((o) => o.value === tab);
				const next = tabItems[(i + (e.key === "ArrowRight" ? 1 : tabItems.length - 1)) % tabItems.length];
				tab = next.value;
			}}
		>
			{#each tabItems as item (item.value)}
				<button
					type="button"
					role="tab"
					class="tab-btn"
					class:on={tab === item.value}
					aria-selected={tab === item.value}
					tabindex={tab === item.value ? 0 : -1}
					onclick={() => (tab = item.value)}
				>
					{item.label}
				</button>
			{/each}
		</div>

		<div class="body">
			{#if tab === "sessions"}
				{#if games.sessions.length}
					<div class="sub-toolbar">
						<ListToolbar bind:query={sessionQuery} bind:sort={sessionSort} placeholder={$_("gameUi.searchScenePlaceholder")} sorts={SESSION_SORTS} />
					</div>
				{/if}
				<ul class="recent">
					{#each filteredSessions as s, i (s.id)}
						<li class="recent-row">
							<button class="row-main" onclick={() => resume(s)} disabled={starting}>
								<span class="num">{filteredSessions.length - i}</span>
								<span class="t"><b>{sceneName(s.currentSceneId)}</b><small title={absolute(s.updatedAt)}>{$_("gameUi.sessionMeta", { values: { clock: clock(s.gameTime), turns: s.headSeq, when: relative(s.updatedAt) } })}{s.parentSessionId ? $_("gameUi.branchSuffix") : ""}</small></span>
								<ChevronRight />
							</button>
							<div class="row-acts">
								<IconButton label={$_("gameUi.copyToChatAria")} size="sm" disabled={copying} onclick={() => void copyToChat(s)}><MessageSquare /></IconButton>
								<IconButton label={$_("gameUi.exportJsonlAria")} size="sm" onclick={() => exportSession(s)}><Download /></IconButton>
								<IconButton label={$_("gameUi.deleteSessionTitle")} size="sm" variant="danger" onclick={() => removeSession(s)}><Trash2 /></IconButton>
							</div>
						</li>
					{:else}
						<li class="none">{games.sessions.length ? $_("gameUi.noResults") : $_("gameUi.noSessions")} {#if !games.sessions.length}· <button class="link" onclick={startNew}>{$_("gameUi.startPlay")}</button>{/if}</li>
					{/each}
				</ul>
			{:else if tab === "characters"}
				{#if (view.characters?.length ?? 0) > 0}
					<div class="sub-toolbar">
						<ListToolbar bind:query={charQuery} bind:sort={charSort} placeholder={$_("gameUi.searchCharPlaceholder")} sorts={CHAR_SORTS} />
					</div>
				{/if}
				<ul class="recent">
					{#each filteredCharacters as c (c.id)}
						<li class="recent-row">
							<div class="row-main static">
								<Avatar name={c.name} src={gameAssetUrl(gameId, c.avatar)} size={36} />
								<span class="t"><b>{c.name}</b><small>{(c.description ?? "").split("\n")[0] || $_("gameUi.noDesc")}</small></span>
							</div>
							<div class="row-acts">
								<Button size="sm" variant="ghost" onclick={() => copyToCharacter(c.id, c.name)}>{#snippet icon()}<Users />{/snippet}{$_("gameUi.copyToCharBtn")}</Button>
							</div>
						</li>
					{:else}
						<li class="none">{(view.characters?.length ?? 0) ? $_("gameUi.noResults") : $_("gameUi.noChars")}</li>
					{/each}
				</ul>
			{:else}
				<div class="check-head">
					<span class="faint">{$_("gameUi.checkHint")}</span>
					<Button size="sm" onclick={revalidate}>{$_("gameUi.recheckBtn")}</Button>
				</div>
				<ul class="issues">
					{#each [...errors, ...warnings] as d, i (i)}
						<li><Badge tone={d.severity === "error" ? "danger" : "warning"}>{d.severity === "error" ? $_("gameUi.sevError") : $_("gameUi.sevWarn")}</Badge><span>{d.text}</span></li>
					{:else}
						<li class="none">{$_("gameUi.noIssues")}</li>
					{/each}
				</ul>
			{/if}
		</div>
	</div>
{/if}

<style>
	.cover-tools {
		position: absolute;
		top: var(--space-3);
		right: var(--space-4);
		display: flex;
		gap: var(--space-2);
		opacity: 0;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.banner:hover .cover-tools,
	.cover-tools:focus-within {
		opacity: 1;
	}
	@media (hover: none) {
		.cover-tools {
			opacity: 1;
		}
	}
	.center {
		display: grid;
		place-items: center;
		height: 100%;
	}
	.detail {
		height: 100%;
		overflow: auto;
	}
	.banner {
		position: relative;
		height: 200px;
	}
	.banner.has-cover {
		background-size: cover;
		background-position: center;
		background-repeat: no-repeat;
	}
	.banner.no-cover {
		height: auto;
		max-width: var(--page-medium);
		margin: 0 auto;
		padding: var(--space-4) var(--space-6) 0;
		display: flex;
		justify-content: flex-end;
	}
	.banner.no-cover .cover-tools {
		position: static;
	}
	.banner.mobile-empty {
		display: none;
	}
	.profile {
		max-width: var(--page-medium);
		margin: var(--space-5) auto 0;
		padding: 0 var(--space-6);
	}
	.profile.no-cover {
		margin-top: var(--space-2);
	}
	.profile-info {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-2);
		min-width: 0;
	}
	.ident {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		max-width: 100%;
	}
	.ident h1 {
		font-size: var(--text-2xl);
		overflow-wrap: anywhere;
	}
	.meta {
		margin: 0;
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.cta {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.lead {
		max-width: var(--page-medium);
		margin: var(--space-4) auto 0;
		padding: 0 var(--space-6);
	}
	.intro {
		margin: 0 0 var(--space-3);
		white-space: pre-wrap;
		color: var(--text-muted);
		line-height: 1.7;
	}
	.intro:last-child {
		margin-bottom: 0;
	}
	.alert {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--danger);
		border-radius: var(--radius-md);
		background: var(--danger-soft);
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.alert :global(svg) {
		width: 16px;
		height: 16px;
		color: var(--danger);
	}
	.alert :global(svg:last-child) {
		margin-left: auto;
		color: var(--text-faint);
	}
	.tabs {
		display: flex;
		align-items: center;
		gap: var(--space-5);
		max-width: var(--page-medium);
		margin: var(--space-5) auto 0;
		padding: 0 var(--space-6);
		box-shadow: inset 0 -1px 0 var(--border);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.tabs::-webkit-scrollbar {
		display: none;
	}
	.tab-btn {
		flex: none;
		white-space: nowrap;
		padding: var(--space-2) 0 var(--space-3);
		border: none;
		border-bottom: 2px solid transparent;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		font-weight: 500;
		cursor: pointer;
		transition:
			color var(--duration-fast) var(--ease),
			border-color var(--duration-fast) var(--ease);
	}
	.tab-btn:hover {
		color: var(--text);
	}
	.tab-btn.on {
		color: var(--text);
		font-weight: 600;
		border-bottom-color: var(--text);
	}
	.tab-btn:focus-visible {
		outline-offset: -2px;
		border-radius: var(--radius-xs);
	}
	.body {
		max-width: var(--page-medium);
		margin: 0 auto;
		padding: 0 var(--space-6) var(--space-10);
	}
	.sub-toolbar {
		display: flex;
		justify-content: flex-end;
		margin-top: var(--space-3);
	}
	.recent,
	.issues {
		list-style: none;
		margin: var(--space-3) 0 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--radius-lg);
		background: var(--surface);
		overflow: hidden;
	}
	.recent-row {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		padding-right: var(--space-2);
		transition: background var(--duration-fast) var(--ease);
	}
	.recent-row:hover {
		background: var(--surface-hover);
	}
	.recent li + li,
	.issues li + li {
		border-top: 1px solid var(--border);
	}
	.row-main {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		border: none;
		background: none;
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.row-main.static {
		cursor: default;
	}
	.row-main:focus-visible {
		outline-offset: -2px;
	}
	.row-main > :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
		color: var(--text-faint);
	}
	.row-main:not(.static):hover b {
		color: var(--accent-text);
	}
	.row-acts {
		display: flex;
		align-items: center;
		gap: 2px;
		flex: none;
	}
	.num {
		width: 28px;
		height: 28px;
		display: grid;
		place-items: center;
		border-radius: 50%;
		background: var(--surface-active);
		font-size: var(--text-xs);
		font-weight: 600;
		flex-shrink: 0;
	}
	.t {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.t small {
		color: var(--text-faint);
		font-size: var(--text-xs);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.none {
		justify-content: center;
		padding: var(--space-6);
		text-align: center;
		color: var(--text-faint);
	}
	.link {
		margin-left: 4px;
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-text);
		font: inherit;
		cursor: pointer;
	}
	.link:hover {
		text-decoration: underline;
	}
	.check-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-top: var(--space-4);
		font-size: var(--text-sm);
	}
	.issues li {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		padding: var(--space-3);
		font-size: var(--text-sm);
	}
	@media (max-width: 900px) {
		.profile {
			padding: 0 var(--space-4);
		}
		.profile.no-cover {
			margin-top: var(--space-4);
		}
		.lead {
			padding: 0 var(--space-4);
		}
		.tabs {
			padding: 0 var(--space-4);
		}
		.body {
			padding: 0 var(--space-4) var(--space-10);
		}
		/* 줄 오른쪽 버튼 셋에 밀려 게임 시각·턴이 잘리지 않게 두 줄까지 */
		.t small {
			white-space: normal;
		}
	}
</style>
