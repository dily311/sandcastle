<script lang="ts">
	import { _ } from "svelte-i18n";
	import {
		BookOpen,
		Check,
		ChevronDown,
		ChevronsUpDown,
		House,
		Images,
		PanelLeft,
		Plus,
		Search,
		Settings,
		UserCircle,
		UserCog,
		Users,
		X,
	} from "@lucide/svelte";
	import { library } from "$/features/character/library.svelte";
	import { relative } from "$/features/scene/time";
	import type { StorySummary } from "$/features/scene/types";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Avatar, IconButton } from "$shared/ui";
	import { layout, SIDEBAR_MAX, SIDEBAR_MIN } from "./layout.svelte";
	import { nav, type Page } from "./nav.svelte";

	interface Props {
		stories: StorySummary[];
		activeStoryId: string | null;
		onopen: (id: string) => void;
		oncreate?: () => void;
		onclose?: () => void;
		ariaLabel?: string;
		showNav?: boolean;
		showBottom?: boolean;
	}

	let {
		stories,
		activeStoryId,
		onopen,
		oncreate,
		onclose,
		ariaLabel,
		showNav = true,
		showBottom = true,
	}: Props = $props();

	const PAGE = 20;
	let shown = $state(PAGE);
	let recentOpen = $state(true);
	let searchOpen = $state(false);
	let convQuery = $state("");

	const cur = $derived(nav.current);
	const resolvedAriaLabel = $derived(ariaLabel ?? $_("settings.chrome.appMenuAria"));
	const convQ = $derived(convQuery.trim().toLowerCase());

	const filtered = $derived(
		stories.filter((s) => {
			if (!convQ) return true;
			const title = (s.title || "").toLowerCase();
			const cast = (s.castActors ?? []).map((a) => a.name.toLowerCase()).join(" ");
			return title.includes(convQ) || cast.includes(convQ);
		}),
	);
	const shownStories = $derived(filtered.slice(0, shown));

	function isSelected(id: string): boolean {
		if (showNav) return cur.page === "scene" && activeStoryId === id;
		return activeStoryId === id;
	}

	function avatarName(story: StorySummary): string {
		return story.castActors?.[0]?.name || story.title || "?";
	}

	function storyTooltip(story: StorySummary): string {
		const title = story.title || $_("scene.untitledStory");
		return story.at ? `${title} · ${relative(story.at)}` : title;
	}

	function openStory(id: string) {
		onopen(id);
		if (showNav) {
			void nav.go({ page: "scene", storyId: id });
		}
	}

	function openHome() {
		void nav.go({ page: "scene", storyId: activeStoryId ?? undefined });
	}

	function openSettings() {
		void nav.go({ page: "settings" });
	}

	const navItems = $derived<{ page: Page; label: string; icon: typeof Users }[]>([
		{ page: "scene", label: $_("nav.home"), icon: House },
		{ page: "character", label: $_("nav.character"), icon: Users },
		{ page: "persona", label: $_("nav.persona"), icon: UserCircle },
		{ page: "lorebook", label: $_("nav.lorebook"), icon: BookOpen },
		{ page: "images", label: $_("nav.images"), icon: Images },
	]);

	function openNav(page: Page) {
		if (page === "scene") {
			openHome();
			return;
		}
		void nav.go({ page } as never);
	}

	$effect(() => {
		if (showBottom && !library.loaded) void library.load();
	});

	const me = $derived(library.persona(library.defaultPersonaId || "default") ?? library.personas[0]);
	let profileOpen = $state(false);
	let meBtn: HTMLButtonElement | undefined = $state();
	let popStyle = $state("");

	function toggleProfile() {
		profileOpen = !profileOpen;
		if (!profileOpen || !meBtn) return;
		const r = meBtn.getBoundingClientRect();
		popStyle = `left:${r.left}px;bottom:${window.innerHeight - r.top + 6}px;max-height:${r.top - 12}px`;
	}

	async function choosePersona(id: string) {
		profileOpen = false;
		await library.setDefaultPersona(id);
		toasts.success(
			$_("settings.chrome.switchedPersona", {
				values: {
					name: library.persona(id)?.name ?? $_("settings.dataSec.counts.personas"),
					locked: "",
				},
			}),
		);
	}

	async function addPersona() {
		profileOpen = false;
		const name = await promptText({
			title: $_("settings.chrome.newPersonaTitle"),
			message: $_("settings.chrome.newPersonaMsg"),
			input: { value: "", placeholder: $_("settings.more3.name") },
			confirmLabel: $_("settings.more.createBtn"),
		});
		if (!name?.trim()) return;
		const p = await call(
			commands.createPersona({
				name: name.trim(),
				alias: null,
				avatar: null,
				description: "",
				worldInfoIds: [],
				tags: [],
				color: "",
				isSystemDefault: false,
			}),
			{ source: "persona" },
		);
		library.personas = [...library.personas, p];
		void nav.go({ page: "persona", personaId: p.id });
	}

	let dragging = $state(false);
	function startResize(e: PointerEvent) {
		e.preventDefault();
		const startX = e.clientX;
		const startW = layout.sidebarWidth;
		dragging = true;
		const move = (ev: PointerEvent) => layout.setSidebarWidth(startW + (ev.clientX - startX));
		const up = () => {
			layout.setSidebarWidth(layout.sidebarWidth, true);
			dragging = false;
			window.removeEventListener("pointermove", move);
			window.removeEventListener("pointerup", up);
			document.body.style.cursor = "";
		};
		document.body.style.cursor = "col-resize";
		window.addEventListener("pointermove", move);
		window.addEventListener("pointerup", up);
	}
	function resizeKey(e: KeyboardEvent) {
		const d = e.key === "ArrowLeft" ? -16 : e.key === "ArrowRight" ? 16 : 0;
		if (!d) return;
		e.preventDefault();
		layout.setSidebarWidth(layout.sidebarWidth + d, true);
	}
</script>

<svelte:window
	onclick={(e) => {
		if (profileOpen && !(e.target as HTMLElement).closest(".profile")) profileOpen = false;
	}}
	onkeydown={(e) => e.key === "Escape" && (profileOpen = false)}
/>

<aside class="sidebar sc-sidebar" aria-label={resolvedAriaLabel} style:--sidebar-width="{layout.sidebarWidth}px">
	{#if showNav}
		<nav aria-label={$_("settings.chrome.navAria")}>
			{#each navItems as it (it.page)}
				<button
					type="button"
					class="item"
					class:on={cur.page === it.page}
					aria-current={cur.page === it.page ? "page" : undefined}
					onclick={() => openNav(it.page)}
				>
					<it.icon /><span>{it.label}</span>
				</button>
			{/each}
		</nav>
	{/if}

	<div class="lists">
		{#if searchOpen || convQuery}
			<div class="sb-search">
				<Search />
				<input
					bind:value={convQuery}
					placeholder={$_("sidebar.searchPlaceholder")}
					aria-label={$_("sidebar.searchChats")}
				/>
				{#if convQuery}
					<button
						type="button"
						class="sb-clear"
						aria-label={$_("common.reset")}
						onclick={() => (convQuery = "")}
					>
						<X />
					</button>
				{/if}
			</div>
		{/if}

		<div class="listbar">
			<button
				type="button"
				class="group head"
				aria-expanded={recentOpen}
				onclick={() => (recentOpen = !recentOpen)}
			>
				<span class="gn">{$_("sidebar.recentChats")}</span><ChevronDown class={recentOpen ? "" : "rot"} />
			</button>
			<span class="sp"></span>
			<IconButton
				label={$_("sidebar.searchChats")}
				size="sm"
				active={searchOpen || !!convQuery}
				onclick={() => {
					searchOpen = !searchOpen;
					if (!searchOpen) convQuery = "";
				}}
			>
				<Search />
			</IconButton>
			{#if oncreate}
				<IconButton label={$_("scene.newStoryAria")} size="sm" onclick={oncreate}>
					<Plus />
				</IconButton>
			{/if}
			{#if onclose}
				<IconButton label={$_("scene.closeListAria")} size="sm" onclick={onclose}>
					<PanelLeft />
				</IconButton>
			{/if}
		</div>

		{#if recentOpen}
			<ul class="tree">
				{#each shownStories as story (story.id)}
					<li class="row" class:on={isSelected(story.id)}>
						<button
							type="button"
							class="open"
							aria-current={isSelected(story.id) ? "true" : undefined}
							title={storyTooltip(story)}
							onclick={() => openStory(story.id)}
						>
							<Avatar name={avatarName(story)} size={18} />
							<span class="t">{story.title || $_("scene.untitledStory")}</span>
						</button>
					</li>
				{/each}
				{#if !shownStories.length}
					<li class="empty">{$_("scene.noStories")}</li>
				{:else if filtered.length > shownStories.length}
					<li>
						<button type="button" class="show-more" onclick={() => (shown += PAGE)}>
							{$_("settings.chrome.showMore")}
							<small>{$_("settings.chrome.remainingCount", { values: { count: filtered.length - shownStories.length } })}</small>
						</button>
					</li>
				{/if}
			</ul>
		{/if}
	</div>

	{#if showBottom}
		<div class="bottom">
			<div class="profile">
				<button
					type="button"
					bind:this={meBtn}
					class="me"
					class:on={cur.page === "persona"}
					aria-haspopup="listbox"
					aria-expanded={profileOpen}
					title={$_("sidebar.defaultProfile")}
					onclick={toggleProfile}
				>
					{#if me}
						<Avatar
							name={me.name}
							src={fileSrc(me.avatar)}
							fit={me.avatarFit}
							color={me.color || null}
							size={26}
						/>
					{/if}
					<span class="who">
						<b>{me?.name || $_("sidebar.noPersona")}</b>
						<small>{me?.alias?.trim() || $_("sidebar.defaultProfile")}</small>
					</span>
					<ChevronsUpDown />
				</button>
				{#if profileOpen}
					<div class="pop" role="listbox" aria-label={$_("sidebar.defaultProfile")} style={popStyle}>
						<p class="pop-head">{$_("sidebar.profileHint")}</p>
						<ul>
							{#each library.personas as p (p.id)}
								<li>
									<button
										type="button"
										role="option"
										aria-selected={p.id === me?.id}
										onclick={() => void choosePersona(p.id)}
									>
										<Avatar
											name={p.name}
											src={fileSrc(p.avatar)}
											fit={p.avatarFit}
											color={p.color || null}
											size={24}
										/>
										<span class="pt">
											<b>{p.name}</b>
											{#if p.alias}<small>{p.alias.trim()}</small>{/if}
										</span>
										{#if p.id === me?.id}<Check />{/if}
									</button>
								</li>
							{/each}
						</ul>
						<div class="pop-foot">
							<button type="button" onclick={() => void addPersona()}><Plus />{$_("sidebar.add")}</button>
							<button
								type="button"
								onclick={() => {
									profileOpen = false;
									void nav.go({ page: "persona", personaId: layout.narrow ? undefined : me?.id });
								}}><UserCog />{$_("sidebar.manage")}</button
							>
						</div>
					</div>
				{/if}
			</div>
			<IconButton
				label={$_("nav.settings")}
				active={cur.page === "settings"}
				aria-current={cur.page === "settings" ? "page" : undefined}
				onclick={openSettings}
			>
				<Settings />
			</IconButton>
		</div>
	{/if}

	{#if !layout.narrow}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
		<div
			class="grip"
			class:drag={dragging}
			role="separator"
			aria-orientation="vertical"
			aria-label={$_("settings.chrome.resizeSidebarAria")}
			aria-valuemin={SIDEBAR_MIN}
			aria-valuemax={SIDEBAR_MAX}
			aria-valuenow={layout.sidebarWidth}
			tabindex="0"
			onpointerdown={startResize}
			onkeydown={resizeKey}
		></div>
	{/if}
</aside>

<style>
	.sidebar {
		display: flex;
		flex-direction: column;
		position: relative;
		width: var(--sidebar-width, 220px);
		flex: none;
		height: 100%;
		padding: 0;
		border-right: 1px solid var(--border);
		background: var(--bg);
		overflow: hidden;
	}
	nav,
	.bottom,
	.listbar {
		display: flex;
		align-items: center;
		gap: 2px;
		margin: var(--space-3) 0 var(--space-1);
	}
	.listbar .group.head {
		flex: 0 1 auto;
		min-width: 0;
		margin: 0;
		padding: 0 0 0 var(--space-1);
		height: 28px;
	}
	.sp {
		flex: 1;
	}
	.gn {
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.group.head :global(svg) {
		flex: none;
	}
	.grip {
		position: absolute;
		top: 0;
		right: -3px;
		bottom: 0;
		z-index: 2;
		width: 7px;
		padding: 0;
		border: none;
		background: transparent;
		cursor: col-resize;
		touch-action: none;
	}
	.grip:hover,
	.grip:focus-visible,
	.grip.drag {
		background: color-mix(in oklab, var(--accent) 35%, transparent);
		outline: none;
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 1px;
		padding: 0 var(--space-2);
	}
	.item {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 32px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		cursor: pointer;
	}
	.item :global(svg) {
		width: 16px;
		height: 16px;
	}
	@media (hover: hover) {
		.item:hover {
			background: var(--surface-hover);
			color: var(--text);
		}
	}
	.item.on {
		background: var(--accent-soft);
		color: var(--text);
		font-weight: 600;
	}
	.item.on :global(svg) {
		color: var(--accent);
	}
	.sb-search {
		display: flex;
		align-items: center;
		gap: 6px;
		margin: var(--space-2) var(--space-2) 0;
		padding: 0 var(--space-2);
		height: var(--control-sm);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface);
		color: var(--text-faint);
	}
	.sb-search:focus-within {
		border-color: var(--accent);
	}
	.sb-search :global(svg) {
		width: 13px;
		height: 13px;
		flex: none;
	}
	.sb-search input {
		flex: 1;
		min-width: 0;
		border: none;
		outline: none;
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-xs);
	}
	.sb-clear {
		display: grid;
		place-items: center;
		padding: 2px;
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-faint);
		cursor: pointer;
	}
	.sb-clear:hover {
		color: var(--text);
		background: var(--surface-hover);
	}
	.lists {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
		overflow: hidden;
	}
	.lists ul {
		padding: 0 var(--space-2);
		overflow-y: auto;
	}
	.lists ul.tree {
		flex: 1;
		min-height: 0;
		padding-bottom: var(--space-2);
	}
	.show-more {
		display: block;
		width: 100%;
		padding: var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.show-more:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.show-more small {
		color: var(--text-faint);
	}
	.group {
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-faint);
	}
	.group.head {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 0;
		border: none;
		background: none;
		font-family: inherit;
		cursor: pointer;
	}
	.group.head:hover {
		color: var(--text-muted);
	}
	.group.head :global(svg) {
		width: 13px;
		height: 13px;
		transition: transform var(--duration-fast) var(--ease);
	}
	.group.head :global(.rot) {
		transform: rotate(-90deg);
	}
	.listbar {
		display: flex;
		align-items: center;
		gap: 2px;
		margin: var(--space-3) 2px var(--space-1);
		padding: 2px 2px 2px var(--space-1);
		border-radius: var(--radius-sm);
	}
	.listbar:hover {
		background: var(--surface-hover);
	}
	.empty {
		margin: var(--space-3) var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.row {
		position: relative;
		display: flex;
		align-items: center;
		border-radius: var(--radius-sm);
	}
	.row:focus-within {
		background: var(--surface-hover);
	}
	@media (hover: hover) {
		.row:hover {
			background: var(--surface-hover);
		}
	}
	.row.on {
		background: var(--surface-active);
	}
	.open {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex: 1;
		min-width: 0;
		height: 30px;
		padding: 0 var(--space-2) 0 calc(var(--space-2) + var(--depth, 0) * 16px);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
	}
	.open:focus-visible {
		outline-offset: -2px;
	}
	.row:hover .open,
	.row.on .open {
		color: var(--text);
	}
	.t {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.bottom {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		padding: var(--space-2) var(--space-2) 0;
		border-top: 1px solid var(--border);
	}
	.profile {
		position: relative;
		flex: 1;
		min-width: 0;
	}
	.pt {
		display: flex;
		flex-direction: column;
		flex: 1;
		min-width: 0;
		line-height: 1.3;
	}
	.pt small {
		color: var(--text-muted);
		font-size: var(--text-xs);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.me {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 40px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.me:hover,
	.me[aria-expanded="true"],
	.me.on {
		background: var(--surface-hover);
	}
	.me > :global(svg) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
		flex-shrink: 0;
	}
	.who {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		line-height: 1.2;
	}
	.who b,
	.who small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.who b {
		font-size: var(--text-sm);
	}
	.who small {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.pop {
		position: fixed;
		z-index: var(--z-popover);
		display: flex;
		flex-direction: column;
		overflow: hidden;
		width: 240px;
		padding: var(--space-1);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		box-shadow: var(--shadow-lg);
	}
	.pop-head {
		padding: var(--space-2) var(--space-2) var(--space-1);
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.pop ul {
		max-height: 260px;
		overflow: auto;
	}
	.pop li:not(:last-child) {
		margin-bottom: var(--space-2);
	}
	.pop li button,
	.pop-foot button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 34px;
		padding: 0 var(--space-2);
		border: none;
		outline-offset: -2px;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		cursor: pointer;
	}
	.pop li button:hover,
	.pop-foot button:hover {
		background: var(--surface-hover);
	}
	.pop li button :global(svg) {
		width: 15px;
		height: 15px;
		color: var(--accent);
	}
	.pop-foot {
		display: flex;
		gap: 2px;
		margin-top: var(--space-1);
		padding-top: var(--space-1);
		border-top: 1px solid var(--border);
	}
	.pop-foot button {
		justify-content: center;
		color: var(--text-muted);
	}
	.pop-foot :global(svg) {
		width: 15px;
		height: 15px;
	}
	@media (pointer: coarse) {
		.item,
		.open {
			height: var(--touch-target);
		}
	}
</style>
