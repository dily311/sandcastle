<script lang="ts">
	import { BookOpen, ChevronLeft, ChevronRight, Copy, CornerUpLeft, Download, EllipsisVertical, Folder, FolderMinus, GitBranch, Menu, Minus, PanelLeft, PanelRight, Pencil, Pin, PinOff, Plus, Square, Trash2, UserRound, Users, X } from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { getCurrentWindow } from "@tauri-apps/api/window";
	import { ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import PluginCommands from "$features/community/PluginCommands.svelte";
	import { admin } from "$features/community/admin.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { toasts } from "$shared/stores/toast.svelte";
	import { overflowFade } from "$shared/ui/overflowFade";
	import { convActions } from "$features/character/actions";
	import { library } from "$features/character/library.svelte";
	import { games } from "$features/game/game.svelte";
	import { lorebook } from "$features/lorebook/lorebook.svelte";
	import { layout } from "./layout.svelte";
	import { nav, type Route } from "./nav.svelte";
	import { panel } from "./panel.svelte";
	import { titlebarMenu } from "./titlebarMenu.svelte";
	import { theme } from "./theme.svelte";
	import { jobs } from "$shared/stores/jobs.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";

	let { showWindowControls = true }: { showWindowControls?: boolean } = $props();

	const appWindow = getCurrentWindow();
	const panelShown = $derived(panel.available && panel.open);

	const SETTINGS = $derived<Record<string, string>>({
		general: $_("settings.tabs.general"),
		chat: $_("settings.tabs.chat"),
		phone: $_("settings.tabs.phone"),
		theme: $_("settings.tabs.theme"),
		shortcut: $_("settings.tabs.shortcut"),
		widget: $_("settings.tabs.widget"),
		api: $_("settings.tabs.api"),
		preset: $_("settings.tabs.preset"),
		regex: $_("settings.tabs.regex"),
		lorebook: $_("settings.tabs.lorebook"),
		data: $_("settings.tabs.data"),
		log: $_("settings.tabs.log"),
		plugins: $_("settings.tabs.plugins"),
		notify: $_("settings.tabs.notify"),
		translate: $_("settings.tabs.translate"),
		tts: $_("settings.tabs.tts"),
		imagegen: $_("settings.tabs.imagegen"),
		activity: $_("settings.tabs.activity"),
		budget: $_("settings.tabs.budget"),
		game: $_("settings.tabs.game"),
		cg: $_("settings.tabs.cg"),
		sync: $_("settings.tabs.sync"),
		community: $_("settings.tabs.community"),
		lint: $_("settings.tabs.lint"),
		memory: $_("settings.tabs.memoryAll"),
		ghostwrite: $_("settings.tabs.ghostwrite"),
		schedule: $_("settings.tabs.schedule"),
		quickreply: $_("settings.tabs.quickreply"),
	});
	// 대화 화면이면 그 대화 (제목 고치기·동작 메뉴)
	const conv = $derived(nav.current.page === "character" && !nav.current.edit ? library.conversation(nav.current.convId) : undefined);
	let renaming = $state(false);
	let draft = $state("");
	function startRename() {
		if (!conv) return;
		draft = conv.title;
		renaming = true;
	}
	async function commitRename() {
		if (!renaming || !conv) return;
		renaming = false;
		if (draft.trim() && draft.trim() !== conv.title) await library.rename(conv.id, draft);
	}
	function focusSelect(el: HTMLInputElement) {
		el.focus();
		el.select();
	}

	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const menuItems = $derived.by((): MenuItem[] => {
		const c = conv;
		if (!c) return [];
		const ch = c.characterId ? library.character(c.characterId) : undefined;
		const parent = (c.meta as { branch?: { parentId: string } } | null)?.branch?.parentId;
		const folders = library.foldersOf(c.characterId ?? "");
		const navChildren: MenuItem[] = [
			{ label: $_("nav.character"), icon: Users, onselect: () => nav.go({ page: "character" }) },
			...(c.characterId
				? [
						{
							label: ch?.name ?? $_("settings.chrome.goToCharPage"),
							icon: UserRound,
							onselect: () => nav.go({ page: "character", charId: c.characterId ?? undefined }),
						},
					]
				: []),
			...(parent && library.conversation(parent)
				? [
						{
							label: $_("settings.chrome.goToParentConv"),
							icon: CornerUpLeft,
							separator: true,
							onselect: () => nav.go({ page: "character", charId: c.characterId ?? undefined, convId: parent }),
						},
					]
				: []),
		];
		return [
			{ label: $_("settings.chrome.navigateMenu"), icon: CornerUpLeft, children: navChildren },
			...(c.characterId
				? [
						{
							label: $_("settings.chrome.newConv"),
							icon: Plus,
							separator: true,
							onselect: async () => {
								const created = await library.createConversation(c.characterId!);
								void nav.go({ page: "character", charId: c.characterId!, convId: created.id });
							},
						},
					]
				: []),
			{ label: c.readMode ? $_("chatExtra.readView.toChatMode") : $_("chatView.readModeAria"), icon: BookOpen, separator: true, onselect: () => void library.setReadMode(c.id, !c.readMode) },
			{ label: $_("settings.chrome.rename"), icon: Pencil, separator: true, onselect: startRename },
			{ label: c.pinned ? $_("settings.chrome.unpin") : $_("settings.chrome.pin"), icon: c.pinned ? PinOff : Pin, onselect: () => library.togglePin(c.id) },
			{
				label: $_("settings.chrome.duplicateFork"),
				icon: Copy,
				separator: true,
				onselect: async () => {
					const d = await library.duplicate(c.id);
					if (d) nav.go({ page: "character", charId: d.characterId ?? undefined, convId: d.id });
				},
			},
			{
				label: $_("settings.chrome.branchFromLast"),
				icon: GitBranch,
				disabled: !c.messageCount,
				onselect: async () => {
					const [last] = await call(commands.getMessages(c.id, 1, null), { source: "chat" });
					if (!last) return;
					const b = await library.branch(c.id, last.id);
					nav.go({ page: "character", charId: b.characterId ?? undefined, convId: b.id });
					toasts.success($_("settings.chrome.branchedToast"));
				},
			},
			...folders.map((f, i) => ({
				label: $_("settings.chrome.moveToFolder", { values: { name: f.name } }),
				icon: Folder,
				separator: i === 0,
				checked: c.folderId === f.id,
				onselect: () => library.move(c.id, f.id),
			})),
			...(c.folderId ? [{ label: $_("settings.chrome.removeFromFolder"), icon: FolderMinus, onselect: () => library.move(c.id, null) }] : []),
			{ label: $_("settings.chrome.exportEllipsis"), icon: Download, separator: true, onselect: () => convActions.exportMenu(c) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, onselect: () => convActions.remove(c) },
		];
	});
	function openMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}

	/** 좁은 화면(대화 외 화면)은 마지막 이름만 보이므로, 추가 동작이 있는 화면에서 상위 경로 이동도 함께 제공 */
	const crumbMenu = $derived.by((): MenuItem[] => (layout.narrow ? title.slice(0, -1).flatMap((t) => (t.to ? [{ label: t.label, icon: ChevronLeft, onselect: () => nav.go(t.to!) }] : [])) : []));
	const fullMenu = $derived.by((): MenuItem[] => {
		const extra = titlebarMenu.items;
		// 대화: 대화 화면이 등록한 항목(대화 목록 열기 등, M97-11)을 맨 위에
		if (conv) return extra.length && menuItems.length ? [...extra, { ...menuItems[0], separator: true }, ...menuItems.slice(1)] : menuItems;
		if (!extra.length) return [];
		if (!crumbMenu.length) return extra;
		return [...crumbMenu, { ...extra[0], separator: true }, ...extra.slice(1)];
	});

	// 지금 화면 이름 (Claude Code 헤더처럼 가운데 왼쪽에 보임)
	// 누르면 그 자리로 가는 경로 (마지막은 지금 화면)
	type Crumb = { label: string; to?: Route };
	const title = $derived.by((): Crumb[] => {
		const r = nav.current;
		switch (r.page) {
			case "character": {
				const ch = library.character(r.charId);
				if (!ch) return [{ label: $_("nav.character") }];
				const top: Crumb[] = [{ label: $_("nav.character"), to: { page: "character" } }, { label: ch.name, to: { page: "character", charId: ch.id } }];
				if (r.edit) return [...top, { label: $_("common.edit") }];
				const conv = library.conversation(r.convId);
				return conv ? [...top, { label: conv.title }] : top;
			}
			case "persona": {
				const p = r.personaId ? library.persona(r.personaId) : undefined;
				return p ? [{ label: $_("nav.persona"), to: { page: "persona" } }, { label: p.alias?.trim() || p.name }] : [{ label: $_("nav.persona") }];
			}
			case "settings": {
				if (layout.narrow && !r.tab) return [{ label: $_("nav.settings") }];
				const tabId = r.tab ?? "general";
				const tabLabel = SETTINGS[tabId] ?? (tabId.startsWith("community:") ? tabId.slice(10) : tabId);
				const tab: Crumb = { label: tabLabel, to: { page: "settings", tab: tabId } };
				if (r.tab === "theme" && r.edit === "fonts") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.more2.fontMgrTitle") }];
				if (r.tab === "data" && r.edit === "trash") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.trash.title") }];
				if (r.tab === "data" && r.edit === "orphans") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.dataSec.orphanManageLabel") }];
				if (r.tab === "imagegen" && r.edit === "presets") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.imageGenSec.presetGroup") }];
				if (r.tab === "widget" && r.edit === "music") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.widgetSec.musicGroup") }];
				if (r.tab === "widget" && r.edit === "shimeji") return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.widgetSec.tabShimeji") }];
				if (r.tab === "widget" && r.edit?.startsWith("shimeji:")) return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("settings.widgetSec.tabShimeji"), to: { page: "settings", tab: "widget", edit: "shimeji" } }, { label: $_("common.edit") }];
				if (r.tab === "memory" && r.edit) return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab];
				if (r.tab === "community" && r.edit) return [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: admin.get(r.edit)?.manifest?.name ?? r.edit }];
				return r.edit ? [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("common.edit") }] : [{ label: $_("nav.settings"), to: { page: "settings" } }, tab];
			}
			case "home":
				return [{ label: $_("nav.home") }];
			case "phone": {
				const PHONE_APPS: Record<string, string> = {
					home: $_("nav.home"),
					messages: $_("settings.chrome.phoneMessages"),
					contacts: $_("settings.chrome.phoneContacts"),
					photos: $_("settings.chrome.phonePhotos"),
					camera: $_("settings.chrome.phoneCamera"),
					calendar: $_("settings.chrome.phoneCalendar"),
					sns: $_("settings.chrome.phoneSns"),
					x: $_("settings.chrome.phoneX"),
					internet: $_("settings.chrome.phoneInternet"),
					settings: $_("nav.settings"),
				};
				if (r.convId) {
					const c = library.conversation(r.convId);
					const ch = c?.characterId ? library.character(c.characterId) : undefined;
					return [
						{ label: $_("nav.phone"), to: { page: "phone" } },
						{ label: $_("settings.chrome.phoneMessages"), to: { page: "phone", app: "messages" } },
						{ label: ch?.name ?? c?.title ?? $_("settings.chrome.phoneChatFallback") },
					];
				}
				if (r.app && r.app !== "home") {
					return [{ label: $_("nav.phone"), to: { page: "phone" } }, { label: PHONE_APPS[r.app] ?? r.app }];
				}
				return [{ label: $_("nav.phone") }];
			}
			case "images":
				return [{ label: $_("nav.images") }];
			case "lorebook": {
				const b = lorebook.book(r.bookId);
				return b ? [{ label: $_("nav.lorebook"), to: { page: "lorebook" } }, { label: b.name }] : [{ label: $_("nav.lorebook") }];
			}
			case "game": {
				const g = games.game(r.gameId);
				if (!g) return [{ label: $_("nav.game") }];
				const top: Crumb[] = [{ label: $_("nav.game"), to: { page: "game" } }, { label: g.title, to: { page: "game", gameId: g.id } }];
				return r.sessionId ? [...top, { label: $_("settings.chrome.gamePlay") }] : r.edit ? [...top, { label: $_("common.edit") }] : top;
			}
		}
	});
	// 탭이 많아 넘치면 휠로 옆으로 넘김
	/** 고른 탭이 탭 줄 밖에 있으면 보이게 옆으로 넘김 (M96-1) */
	function showWhenOn(node: HTMLElement, on: boolean) {
		const reveal = (v: boolean) => v && node.scrollIntoView({ block: "nearest", inline: "nearest" });
		reveal(on);
		return { update: reveal };
	}

	function wheelTabs(e: WheelEvent) {
		const el = e.currentTarget as HTMLElement;
		if (el.scrollWidth <= el.clientWidth || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
		e.preventDefault();
		el.scrollLeft += e.deltaY;
	}

	/** 닫기: 파일 작업이 남았으면 알리고 (대기열은 메모리에만 — 끄면 기다리던 것은 하지 않음, 5-E-28) */
	async function closeApp() {
		const n = jobs.pending;
		if (n && !(await confirmAction({ title: $_("settings.chrome.pendingJobsTitle"), message: $_("settings.chrome.pendingJobsMsg", { values: { count: n } }), confirmLabel: $_("settings.chrome.forceQuitBtn"), danger: true }))) return;
		await appWindow.close();
	}
</script>

<!-- 프로그램 헤더: 사이드바 · 뒤로/앞으로 · 화면 제목 · (빈 곳은 창 끌기) · 더 보기 · 오른쪽 패널 · 창 버튼 -->
<header class="titlebar sc-titlebar" class:frameless={theme.setting.isFrameless} class:desktop={!layout.mobile} class:mobile={layout.mobile} class:narrow={layout.narrow} class:hidden={layout.narrow && layout.chromeHidden} style:--sidebar-width="{layout.sidebarWidth}px" data-tauri-drag-region>
	{#if layout.narrow}
		<!-- 휴대폰: 메뉴 · 뒤로 · 지금 화면 이름 · 더 보기 · 패널 -->
		<IconButton label={$_("settings.chrome.menuTitle")} onclick={() => layout.toggleSidebar()}><Menu /></IconButton>
		{#if nav.canBack}<IconButton label={$_("settings.chrome.backAria")} onclick={() => nav.back()}><ChevronLeft /></IconButton>{/if}
	{:else}
		<div class="left-zone" class:sidebar-open={layout.sidebar} data-tauri-drag-region>
			<IconButton label={layout.sidebar ? $_("settings.chrome.closeSidebar") : $_("settings.chrome.openSidebar")} size="sm" active={layout.sidebar} onclick={() => layout.toggleSidebar()}>
				<PanelLeft />
			</IconButton>
		</div>
		<div class="history">
			<IconButton label={$_("settings.chrome.backShortcut")} size="sm" disabled={!nav.canBack} onclick={() => nav.back()}><ChevronLeft /></IconButton>
			<IconButton label={$_("settings.chrome.forwardShortcut")} size="sm" disabled={!nav.canForward} onclick={() => nav.forward()}><ChevronRight /></IconButton>
		</div>
	{/if}
	<h1 class="title" data-tauri-drag-region>
		{#each layout.narrow ? title.slice(-1) : title as t, j (j)}
			{@const i = layout.narrow ? title.length - 1 : j}
			{#if j > 0}<span class="sep" aria-hidden="true">/</span>{/if}
			{#if conv && i === title.length - 1}
				{#if renaming}
					<input
						class="rename"
						bind:value={draft}
						use:focusSelect
						aria-label={$_("settings.chrome.convTitle")}
						onblur={commitRename}
						onkeydown={(e) => {
							if (e.key === "Enter") commitRename();
							if (e.key === "Escape") renaming = false;
						}}
					/>
				{:else}
					<button class="crumb last" title={$_("settings.chrome.clickToRename")} onclick={startRename}>{t.label}</button>
				{/if}
			{:else if t.to && i < title.length - 1}
				<button class="crumb" title={$_("settings.chrome.goToNamed", { values: { label: t.label } })} onclick={() => nav.go(t.to!)}>{t.label}</button>
			{:else}
				<span class:last={i === title.length - 1}>{t.label}</span>
			{/if}
		{/each}
	</h1>
	<div class="drag" data-tauri-drag-region></div>

	<PluginCommands />
	{#if fullMenu.length}
		<IconButton label={conv ? $_("settings.chrome.convActions") : $_("common.more")} size={layout.narrow ? "md" : "sm"} onclick={openMenu}>
			<EllipsisVertical />
		</IconButton>
	{/if}
	{#if panel.available}
		<IconButton label={panel.open ? $_("settings.chrome.closeRightPanel") : $_("settings.chrome.openRightPanel")} size={layout.narrow ? "md" : "sm"} active={panel.open} onclick={() => panel.toggle()}>
			<PanelRight />
		</IconButton>
	{/if}
	{#if !layout.narrow}
	<div class="right-zone" class:panel={panelShown}>
		{#if panelShown}
			<div class="ptabs" role="tablist" aria-label={$_("settings.chrome.rightPanelAria")} onwheel={wheelTabs} use:overflowFade>
				{#each panel.allTabs as t (t.id)}
					<button
						role="tab"
						class="ptab"
						class:on={panel.tab === t.id}
						aria-selected={panel.tab === t.id}
						aria-label={t.label}
						title={$_("settings.chrome.dragTabTitle", { values: { label: t.label } })}
						onclick={() => (panel.tab = t.id)}
						use:showWhenOn={panel.tab === t.id}
						{...panel.tabDrag(t.id)}
					>
						<t.icon />
					</button>
				{/each}
			</div>
		{/if}
		{@render winButtons()}
	</div>
	{:else}
		<!-- 좁은 창(모바일 레이아웃)이어도 데스크톱 앱이면 창 버튼은 남긴다 -->
		{@render winButtons()}
	{/if}
</header>
<ContextMenu at={menu} items={fullMenu} label={$_("settings.chrome.navMenuAria")} sheet onclose={() => (menu = null)} />

{#snippet winButtons()}
	{#if showWindowControls && theme.setting.isFrameless && layout.desktop}
		<div class="win">
			<button aria-label={$_("settings.chrome.minimize")} title={$_("settings.chrome.minimize")} onclick={() => appWindow.minimize()}><Minus /></button>
			<button aria-label={$_("settings.chrome.maximize")} title={$_("settings.chrome.maximize")} onclick={() => appWindow.toggleMaximize()}><Square /></button>
			<button class="close" aria-label={$_("common.close")} title={$_("common.close")} onclick={closeApp}><X /></button>
		</div>
	{/if}
{/snippet}

<style>
	.titlebar {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		height: var(--titlebar-height);
		padding-left: var(--space-2);
		background: var(--bg);
		border-bottom: 1px solid var(--border);
		flex: none;
		user-select: none;
		transition: height 180ms ease, opacity 150ms ease, border-color 150ms ease;
	}
	.titlebar.hidden {
		height: 0;
		min-height: 0;
		overflow: hidden;
		opacity: 0;
		border-bottom-color: transparent;
		pointer-events: none;
	}
	/* 좁은 화면 배치 (위 마크업의 layout.narrow 분기와 같은 기준). 높이만 휴대폰(.mobile)에서 크게 — tokens.css */
	.titlebar.narrow {
		padding: 0 var(--space-1);
	}
	.left-zone {
		display: flex;
		align-items: center;
		flex: none;
		height: 100%;
		margin-right: var(--space-4);
	}
	.left-zone.sidebar-open {
		width: calc(var(--sidebar-width, 220px) - var(--space-2));
		margin-right: var(--space-2);
		border-right: 1px solid var(--border);
	}
	.titlebar.narrow .title {
		flex: 1;
		font-size: var(--text-md, 15px);
		margin: 0 var(--space-1);
	}
	.titlebar.narrow .crumb {
		max-width: 100%;
	}
	.titlebar.narrow .drag {
		display: none;
	}
	.history {
		display: flex;
		margin: 0 var(--space-1);
	}
	.title {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		margin: 0 var(--space-2);
		font-size: var(--text-sm);
		font-weight: 500;
		color: var(--text-muted);
		white-space: nowrap;
		/* 경로가 길면 앞 조각부터 줄어들고 넘친 것은 잘라 냄 (M97-5) */
		overflow: hidden;
	}
	.title span {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.crumb {
		min-width: 0;
		flex-shrink: 1;
		max-width: 360px;
		padding: 2px 6px;
		margin: 0 -6px;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		font: inherit;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: text;
	}
	.crumb:not(.last) {
		color: inherit;
		cursor: pointer;
	}
	.crumb:hover {
		background: var(--surface-hover);
	}
	.rename {
		/* 좁은 창에서도 넘치지 않게 (M97-5) */
		width: min(260px, 100%);
		min-width: 80px;
		height: 24px;
		padding: 0 6px;
		border: 1px solid var(--accent);
		border-radius: var(--radius-xs);
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-weight: 600;
		outline: none;
	}
	.title :global(.icon-btn) {
		width: 22px;
		height: 22px;
	}
	.title .last {
		color: var(--text);
		font-weight: 600;
	}
	.sep {
		flex: none;
		color: var(--text-faint);
	}
	.history :global(.icon-btn) {
		width: 24px;
	}
	.drag {
		flex: 1;
		align-self: stretch;
	}
	.right-zone {
		display: flex;
		align-items: center;
		align-self: stretch;
		gap: var(--space-1);
		min-width: 0;
		flex: none;
	}
	.right-zone.panel {
		width: var(--panel-width);
		margin-left: var(--space-1);
		padding-left: var(--space-2);
		border-left: 1px solid var(--border);
		margin-bottom: -1px;
		border-bottom: 1px solid var(--bg);
	}
	/* 탭이 많으면 줄어들고 옆으로 넘김 (창 버튼은 밀려나지 않게) */
	.ptabs {
		display: flex;
		align-items: center;
		gap: 1px;
		flex: 1;
		min-width: 0;
		margin-right: auto;
		overflow-x: auto;
		scrollbar-width: none;
		padding: 0 6px 0 2px;
	}
	.ptabs::-webkit-scrollbar {
		display: none;
	}
	.ptab {
		flex: none;
		display: grid;
		place-items: center;
		width: 24px;
		height: 24px;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
		transition:
			background var(--duration-fast) var(--ease),
			color var(--duration-fast) var(--ease);
	}
	.ptab :global(svg) {
		width: 14px;
		height: 14px;
	}
	.ptab:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.ptab:focus-visible {
		outline-offset: -2px;
	}
	.ptab.on {
		background: var(--accent-soft);
		color: var(--accent-text);
	}
	.ptab.on :global(svg) {
		color: var(--accent);
	}
	.win {
		display: flex;
		flex: none;
		align-self: stretch;
		margin-left: var(--space-1);
		padding-left: var(--space-1);
	}
	.win button {
		display: grid;
		place-items: center;
		width: 44px;
		border: none;
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.win button:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.win button:focus-visible {
		outline-offset: -2px;
	}
	.win .close:hover {
		background: var(--danger);
		color: white;
	}
	.win :global(svg) {
		width: 14px;
		height: 14px;
	}
</style>
