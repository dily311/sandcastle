<script lang="ts">
	import {
		ChevronLeft,
		ChevronRight,
		CornerUpLeft,
		EllipsisVertical,
		Menu,
		Minus,
		PanelLeft,
		PanelRight,
		Pencil,
		Pin,
		PinOff,
		Plus,
		Square,
		Trash2,
		UserRound,
		Users,
		X,
	} from "@lucide/svelte";
	import { _ } from "svelte-i18n";
	import { getCurrentWindow } from "@tauri-apps/api/window";
	import { library } from "$/features/character/library.svelte";
	import { lorebook } from "$/features/lorebook/lorebook.svelte";
	import { sceneStore, type SceneStore } from "$/features/scene/sceneStore.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { overflowFade } from "$shared/ui/overflowFade";
	import { layout } from "./layout.svelte";
	import { nav, type Route } from "./nav.svelte";
	import { panel } from "./panel.svelte";
	import { theme } from "./theme.svelte";
	import { titlebarMenu } from "./titlebarMenu.svelte";

	interface Props {
		showWindowControls?: boolean;
		scene?: SceneStore;
		onStartStory?: (charId: string) => void;
	}

	let { showWindowControls = true, scene = sceneStore, onStartStory }: Props = $props();

	const panelShown = $derived(panel.available && panel.open);

	const SETTINGS = $derived<Record<string, string>>({
		general: $_("settings.tabs.general"),
		chat: $_("settings.tabs.chat"),
		theme: $_("settings.tabs.theme"),
		api: $_("settings.tabs.api"),
		budget: $_("settings.tabs.budget"),
		plugins: $_("settings.tabs.plugins"),
		library: $_("settings.tabs.library"),
		prompts: $_("settings.tabs.prompts"),
		activity: $_("settings.tabs.activity"),
		lint: $_("settings.tabs.lint"),
		log: $_("settings.tabs.log"),
		preset: $_("settings.tabs.preset"),
	});

	const story = $derived(nav.current.page === "scene" ? scene.activeStory : null);
	let renaming = $state(false);
	let draft = $state("");

	function startRename() {
		if (!story) return;
		draft = story.title;
		renaming = true;
	}

	async function commitRename() {
		if (!renaming || !story) return;
		renaming = false;
		if (draft.trim() && draft.trim() !== story.title) {
			await scene.renameStory(story.id, draft);
		}
	}

	function focusSelect(el: HTMLInputElement) {
		el.focus();
		el.select();
	}

	async function removeStory() {
		const s = story;
		if (!s) return;
		const ok = await confirmAction({
			title: $_("convCard.deleteTitle"),
			message: $_("convCard.deleteMsg", { values: { title: s.title || $_("convCard.untitled") } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		await scene.deleteStory(s.id);
		if (nav.current.page === "scene" && nav.current.storyId === s.id) {
			void nav.replace({ page: "scene", storyId: scene.activeStoryId ?? undefined });
		}
	}

	let menu = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const menuItems = $derived.by((): MenuItem[] => {
		const s = story;
		if (!s) return [];
		const mainCharId = s.people[0] ?? null;
		const ch = mainCharId ? library.character(mainCharId) : undefined;
		const navChildren: MenuItem[] = [
			{ label: $_("nav.character"), icon: Users, onselect: () => void nav.go({ page: "character" }) },
			...(mainCharId
				? [
						{
							label: ch?.name ?? $_("settings.chrome.goToCharPage"),
							icon: UserRound,
							onselect: () => void nav.go({ page: "character", charId: mainCharId }),
						},
					]
				: []),
		];
		return [
			{ label: $_("settings.chrome.navigateMenu"), icon: CornerUpLeft, children: navChildren },
			...(mainCharId && onStartStory
				? [
						{
							label: $_("settings.chrome.newConv"),
							icon: Plus,
							separator: true,
							onselect: () => onStartStory(mainCharId),
						},
					]
				: []),
			{ label: $_("settings.chrome.rename"), icon: Pencil, separator: true, onselect: startRename },
			{
				label: s.pinned ? $_("settings.chrome.unpin") : $_("settings.chrome.pin"),
				icon: s.pinned ? PinOff : Pin,
				onselect: () => void scene.pinStory(s.id, !s.pinned),
			},
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void removeStory() },
		];
	});

	function openMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = { x: r.right, y: r.bottom + 4, align: "end" };
	}

	type Crumb = { label: string; to?: Route };
	const title = $derived.by((): Crumb[] => {
		const r = nav.current;
		switch (r.page) {
			case "scene": {
				const s = scene.activeStory;
				if (!s) return [{ label: $_("nav.home") }];
				const mainCharId = s.people[0];
				const ch = mainCharId ? library.character(mainCharId) : undefined;
				const charName = ch?.name ?? s.castActors?.[0]?.name;
				const label = s.title || $_("convCard.untitled");
				if (mainCharId && charName) {
					return [
						{ label: $_("nav.character"), to: { page: "character" } },
						{ label: charName, to: { page: "character", charId: mainCharId } },
						{ label },
					];
				}
				return [{ label: $_("nav.home"), to: { page: "scene" } }, { label }];
			}
			case "character": {
				const ch = r.charId ? library.character(r.charId) : undefined;
				if (!ch) return [{ label: $_("nav.character") }];
				const top: Crumb[] = [
					{ label: $_("nav.character"), to: { page: "character" } },
					{ label: ch.name, to: { page: "character", charId: ch.id } },
				];
				return r.edit ? [...top, { label: $_("common.edit") }] : top;
			}
			case "persona": {
				const p = r.personaId ? library.persona(r.personaId) : undefined;
				return p
					? [{ label: $_("nav.persona"), to: { page: "persona" } }, { label: p.alias?.trim() || p.name }]
					: [{ label: $_("nav.persona") }];
			}
			case "settings": {
				if (layout.narrow && !r.tab) return [{ label: $_("nav.settings") }];
				const tabId = r.tab ?? "api";
				const tabLabel = SETTINGS[tabId] ?? tabId;
				const tab: Crumb = { label: tabLabel, to: { page: "settings", tab: tabId } };
				return r.edit
					? [{ label: $_("nav.settings"), to: { page: "settings" } }, tab, { label: $_("common.edit") }]
					: [{ label: $_("nav.settings"), to: { page: "settings" } }, tab];
			}
			case "images":
				return [{ label: $_("nav.images") }];
			case "lorebook": {
				const b = lorebook.book(r.bookId);
				return b
					? [{ label: $_("nav.lorebook"), to: { page: "lorebook" } }, { label: b.name }]
					: [{ label: $_("nav.lorebook") }];
			}
		}
	});

	const crumbMenu = $derived.by((): MenuItem[] =>
		layout.narrow
			? title.slice(0, -1).flatMap((t) => (t.to ? [{ label: t.label, icon: ChevronLeft, onselect: () => void nav.go(t.to!) }] : []))
			: [],
	);
	const fullMenu = $derived.by((): MenuItem[] => {
		const extra = titlebarMenu.items;
		if (story) {
			return extra.length && menuItems.length ? [...extra, { ...menuItems[0], separator: true }, ...menuItems.slice(1)] : menuItems;
		}
		if (!extra.length) return [];
		if (!crumbMenu.length) return extra;
		return [...crumbMenu, { ...extra[0], separator: true }, ...extra.slice(1)];
	});

	function showWhenOn(node: HTMLElement, on: boolean) {
		const reveal = (v: boolean) => {
			if (v && typeof node.scrollIntoView === "function") {
				node.scrollIntoView({ block: "nearest", inline: "nearest" });
			}
		};
		reveal(on);
		return { update: reveal };
	}

	function wheelTabs(e: WheelEvent) {
		const el = e.currentTarget as HTMLElement;
		if (el.scrollWidth <= el.clientWidth || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
		e.preventDefault();
		el.scrollLeft += e.deltaY;
	}

	async function minimizeWindow() {
		await getCurrentWindow().minimize?.();
	}

	async function toggleMaximizeWindow() {
		await getCurrentWindow().toggleMaximize?.();
	}

	async function closeApp() {
		await getCurrentWindow().close?.();
	}
</script>

<header
	class="titlebar sc-titlebar"
	class:frameless={theme.setting.isFrameless}
	class:desktop={!layout.mobile}
	class:mobile={layout.mobile}
	class:narrow={layout.narrow}
	class:hidden={layout.narrow && layout.chromeHidden}
	style:--sidebar-width="{layout.sidebarWidth}px"
	data-tauri-drag-region
>
	{#if layout.narrow}
		<IconButton label={$_("settings.chrome.menuTitle")} onclick={() => layout.toggleSidebar()}><Menu /></IconButton>
		{#if nav.canBack}<IconButton label={$_("settings.chrome.backAria")} onclick={() => void nav.back()}><ChevronLeft /></IconButton>{/if}
	{:else}
		<div class="left-zone" class:sidebar-open={layout.sidebar} data-tauri-drag-region>
			<IconButton
				label={layout.sidebar ? $_("settings.chrome.closeSidebar") : $_("settings.chrome.openSidebar")}
				size="sm"
				active={layout.sidebar}
				onclick={() => layout.toggleSidebar()}
			>
				<PanelLeft />
			</IconButton>
		</div>
		<div class="history">
			<IconButton label={$_("settings.chrome.backShortcut")} size="sm" disabled={!nav.canBack} onclick={() => void nav.back()}><ChevronLeft /></IconButton>
			<IconButton label={$_("settings.chrome.forwardShortcut")} size="sm" disabled={!nav.canForward} onclick={() => void nav.forward()}><ChevronRight /></IconButton>
		</div>
	{/if}
	<h1 class="title" data-tauri-drag-region>
		{#each layout.narrow ? title.slice(-1) : title as t, j (j)}
			{@const i = layout.narrow ? title.length - 1 : j}
			{#if j > 0}<span class="sep" aria-hidden="true">/</span>{/if}
			{#if story && i === title.length - 1}
				{#if renaming}
					<input
						class="rename"
						bind:value={draft}
						use:focusSelect
						aria-label={$_("settings.chrome.convTitle")}
						onblur={commitRename}
						onkeydown={(e) => {
							if (e.key === "Enter") void commitRename();
							if (e.key === "Escape") renaming = false;
						}}
					/>
				{:else}
					<button type="button" class="crumb last" title={$_("settings.chrome.clickToRename")} onclick={startRename}>{t.label}</button>
				{/if}
			{:else if t.to && i < title.length - 1}
				<button type="button" class="crumb" title={$_("settings.chrome.goToNamed", { values: { label: t.label } })} onclick={() => void nav.go(t.to!)}>{t.label}</button>
			{:else}
				<span class:last={i === title.length - 1}>{t.label}</span>
			{/if}
		{/each}
	</h1>
	<div class="drag" data-tauri-drag-region></div>

	{#if fullMenu.length}
		<IconButton label={story ? $_("settings.chrome.convActions") : $_("common.more")} size={layout.narrow ? "md" : "sm"} onclick={openMenu}>
			<EllipsisVertical />
		</IconButton>
	{/if}
	{#if panel.available}
		<IconButton
			label={panel.open ? $_("settings.chrome.closeRightPanel") : $_("settings.chrome.openRightPanel")}
			size={layout.narrow ? "md" : "sm"}
			active={panel.open}
			onclick={() => panel.toggle()}
		>
			<PanelRight />
		</IconButton>
	{/if}
	{#if !layout.narrow}
		<div class="right-zone" class:panel={panelShown}>
			{#if panelShown}
				<div class="ptabs" role="tablist" aria-label={$_("settings.chrome.rightPanelAria")} onwheel={wheelTabs} use:overflowFade>
					{#each panel.allTabs as t (t.id)}
						<button
							type="button"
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
		{@render winButtons()}
	{/if}
</header>
<ContextMenu at={menu} items={fullMenu} label={$_("settings.chrome.navMenuAria")} sheet onclose={() => (menu = null)} />

{#snippet winButtons()}
	{#if showWindowControls && theme.setting.isFrameless && layout.desktop}
		<div class="win">
			<button type="button" aria-label={$_("settings.chrome.minimize")} title={$_("settings.chrome.minimize")} onclick={() => void minimizeWindow()}><Minus /></button>
			<button type="button" aria-label={$_("settings.chrome.maximize")} title={$_("settings.chrome.maximize")} onclick={() => void toggleMaximizeWindow()}><Square /></button>
			<button type="button" class="close" aria-label={$_("common.close")} title={$_("common.close")} onclick={() => void closeApp()}><X /></button>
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
