<script lang="ts">
	import { _ } from "svelte-i18n";
	import {
		BookOpen,
		Check,
		ChevronDown,
		ChevronsUpDown,
		House,
		Images,
		ListFilter,
		PanelLeft,
		Pencil,
		Pin,
		PinOff,
		Plus,
		Search,
		Settings,
		Trash2,
		UserCircle,
		UserCog,
		Users,
		X,
	} from "@lucide/svelte";
	import { library } from "$/features/character/library.svelte";
	import ConvCard from "$/features/scene/ConvCard.svelte";
	import type { StorySummary } from "$/features/scene/types";
	import { call, commands } from "$shared/ipc/client";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Avatar, ContextMenu, IconButton, type MenuItem } from "$shared/ui";
	import { layout, SIDEBAR_MAX, SIDEBAR_MIN } from "./layout.svelte";
	import { nav, type Page } from "./nav.svelte";

	interface Props {
		stories: StorySummary[];
		activeStoryId: string | null;
		onopen: (id: string) => void;
		oncreate?: (charId?: string) => void;
		onclose?: () => void;
		onrename?: (id: string, title: string) => void;
		onpin?: (id: string, pinned: boolean) => void;
		ondelete?: (id: string) => void;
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
		onrename,
		onpin,
		ondelete,
		ariaLabel,
		showNav = true,
		showBottom = true,
	}: Props = $props();

	type SortBy = "recent" | "name";
	type GroupBy = "none" | "character";
	type GroupSortBy = "recent" | "name";

	const SORT_KEYS: SortBy[] = ["recent", "name"];
	const SORT_LABEL = $derived<Record<SortBy, string>>({
		recent: $_("settings.chrome.sortUpdated"),
		name: $_("settings.chrome.sortName"),
	});
	const GROUP_SORT_LABEL = $derived<Record<GroupSortBy, string>>({
		recent: $_("settings.chrome.groupSortRecent"),
		name: $_("settings.chrome.groupSortName"),
	});

	interface Pref {
		pinnedOpen: boolean;
		recentOpen: boolean;
		sortBy: SortBy;
		desc: boolean;
		group: GroupBy;
		groupSortBy: GroupSortBy;
		groupSortDesc: boolean;
		char: string | null;
		showAvatar: boolean;
	}

	const PREF = "sc.sidebar.list";
	const DEFAULT_PREF: Pref = {
		pinnedOpen: true,
		recentOpen: true,
		sortBy: "recent",
		desc: true,
		group: "character",
		groupSortBy: "recent",
		groupSortDesc: true,
		char: null,
		showAvatar: true,
	};

	function readPref(): Pref {
		try {
			const p = JSON.parse(localStorage.getItem(PREF) ?? "{}");
			return {
				pinnedOpen: p.pinnedOpen !== false,
				recentOpen: p.recentOpen !== false,
				sortBy: p.sortBy === "name" ? "name" : "recent",
				desc: p.desc !== false,
				group: p.group === "none" ? "none" : "character",
				groupSortBy: p.groupSortBy === "name" ? "name" : "recent",
				groupSortDesc: p.groupSortDesc !== false,
				char: typeof p.char === "string" ? p.char : null,
				showAvatar: p.showAvatar !== false,
			};
		} catch {
			return { ...DEFAULT_PREF };
		}
	}

	const pref0 = readPref();
	let pinnedOpen = $state(pref0.pinnedOpen);
	let recentOpen = $state(pref0.recentOpen);
	let sortBy = $state<SortBy>(pref0.sortBy);
	let desc = $state(pref0.desc);
	let group = $state<GroupBy>(pref0.group);
	let groupSortBy = $state<GroupSortBy>(pref0.groupSortBy);
	let groupSortDesc = $state(pref0.groupSortDesc);
	let charFilter = $state<string | null>(pref0.char);
	let showAvatar = $state(pref0.showAvatar);

	$effect(() => {
		try {
			localStorage.setItem(
				PREF,
				JSON.stringify({
					pinnedOpen,
					recentOpen,
					sortBy,
					desc,
					group,
					groupSortBy,
					groupSortDesc,
					char: charFilter,
					showAvatar,
				} satisfies Pref),
			);
		} catch {
			// ignore storage failure
		}
	});

	const PAGE = 20;
	let shown = $state(PAGE);
	let groupShown = $state<Record<string, number>>({});
	let searchOpen = $state(false);
	let convQuery = $state("");
	let folded = $state<Set<string>>(new Set());

	const cur = $derived(nav.current);
	const navPage = $derived(cur.page === "scene" && activeStoryId ? "character" : cur.page);
	const resolvedAriaLabel = $derived(ariaLabel ?? $_("settings.chrome.appMenuAria"));
	const convQ = $derived(convQuery.trim().toLowerCase());
	const nameOrder = new Intl.Collator("ko");

	function hostIdOf(s: StorySummary): string {
		return s.people[0] ?? s.castActors?.[0]?.id ?? "__none__";
	}

	function hostOf(id: string, sample?: StorySummary) {
		const ch = id !== "__none__" ? library.character(id) : undefined;
		const fallbackActor = sample?.castActors?.find((a) => a.id === id) ?? sample?.castActors?.[0];
		return {
			id,
			name: ch?.name || fallbackActor?.name || $_("settings.dataSec.counts.characters"),
			avatar: ch?.avatar ?? null,
			avatarFit: ch?.avatarFit ?? null,
			color: ch?.color ?? null,
		};
	}

	const hostOptions = $derived.by(() => {
		const seen = new Map<string, string>();
		for (const c of library.characters) seen.set(c.id, c.name);
		for (const s of stories) {
			const hid = hostIdOf(s);
			if (hid !== "__none__" && !seen.has(hid)) {
				seen.set(hid, hostOf(hid, s).name);
			}
		}
		return [...seen.entries()]
			.map(([id, name]) => ({ id, name }))
			.sort((a, b) => nameOrder.compare(a.name, b.name));
	});

	$effect(() => {
		if (charFilter && stories.length && !hostOptions.some((h) => h.id === charFilter)) {
			charFilter = null;
		}
	});

	const customized = $derived(
		sortBy !== DEFAULT_PREF.sortBy ||
			desc !== DEFAULT_PREF.desc ||
			group !== DEFAULT_PREF.group ||
			groupSortBy !== DEFAULT_PREF.groupSortBy ||
			groupSortDesc !== DEFAULT_PREF.groupSortDesc ||
			charFilter !== null ||
			!showAvatar,
	);

	function resetView() {
		({ sortBy, desc, group, groupSortBy, groupSortDesc, showAvatar } = { ...DEFAULT_PREF });
		charFilter = null;
		shown = PAGE;
		groupShown = {};
	}

	const base = $derived(
		stories.filter((s) => {
			const hid = hostIdOf(s);
			if (charFilter && hid !== charFilter) return false;
			if (!convQ) return true;
			const title = (s.title || "").toLowerCase();
			const hostName = hostOf(hid, s).name.toLowerCase();
			const cast = (s.castActors ?? []).map((a) => a.name.toLowerCase()).join(" ");
			return title.includes(convQ) || hostName.includes(convQ) || cast.includes(convQ);
		}),
	);

	function sortStories(list: StorySummary[]): StorySummary[] {
		const sign = desc ? -1 : 1;
		return [...list].sort((a, b) => {
			if (sortBy === "name") {
				return sign * nameOrder.compare(a.title || "", b.title || "");
			}
			const ta = a.at ?? 0;
			const tb = b.at ?? 0;
			if (ta !== tb) return sign * (ta - tb);
			return 0;
		});
	}

	const pinned = $derived(sortStories(base.filter((s) => s.pinned)));
	const unpinned = $derived(sortStories(base.filter((s) => !s.pinned)));
	const rootsShown = $derived(unpinned.slice(0, shown));
	const limitOf = (id: string) => groupShown[id] ?? shown;

	const sections = $derived.by(() => {
		const m = new Map<string, StorySummary[]>();
		for (const s of unpinned) {
			const hid = hostIdOf(s);
			const group = m.get(hid);
			if (group) group.push(s);
			else m.set(hid, [s]);
		}
		return [...m.entries()]
			.map(([id, list]) => ({
				id,
				name: hostOf(id, list[0]).name,
				list,
				latestAt: Math.max(0, ...list.map((s) => s.at ?? 0)),
			}))
			.sort((a, b) => {
				const v =
					groupSortBy === "name"
						? nameOrder.compare(a.name, b.name)
						: a.latestAt - b.latestAt;
				return groupSortDesc ? -v : v;
			});
	});

	const charName = $derived(
		charFilter
			? (hostOptions.find((h) => h.id === charFilter)?.name ?? $_("settings.dataSec.counts.characters"))
			: $_("settings.chrome.allChars"),
	);

	function toggleFold(id: string) {
		const next = new Set(folded);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		folded = next;
	}

	function isSelected(id: string): boolean {
		if (showNav) return cur.page === "scene" && activeStoryId === id;
		return activeStoryId === id;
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

	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; storyId?: string } | null>(null);
	const menuFor = $derived(menu?.storyId ?? null);

	function viewMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const pick = (fn: () => void) => () => {
			fn();
			shown = PAGE;
			groupShown = {};
		};
		menu = {
			at: { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				{
					label: $_("settings.chrome.groupBy"),
					value: group === "character" ? $_("settings.dataSec.counts.characters") : $_("settings.chrome.subGroupNone"),
					children: [
						{ label: $_("settings.chrome.subGroupNone"), checked: group === "none", onselect: pick(() => (group = "none")) },
						{ label: $_("settings.dataSec.counts.characters"), checked: group === "character", onselect: pick(() => (group = "character")) },
					],
				},
				{
					label: $_("settings.chrome.groupSort"),
					value: GROUP_SORT_LABEL[groupSortBy],
					visible: group !== "none",
					children: [
						...(Object.keys(GROUP_SORT_LABEL) as GroupSortBy[]).map((k) => ({
							id: k,
							label: GROUP_SORT_LABEL[k],
							checked: groupSortBy === k,
							onselect: () => (groupSortBy = k),
						})),
						{ id: "desc", label: $_("settings.chrome.desc"), separator: true, checked: groupSortDesc, onselect: () => (groupSortDesc = true) },
						{ id: "asc", label: $_("settings.chrome.asc"), checked: !groupSortDesc, onselect: () => (groupSortDesc = false) },
					],
				},
				{
					label: $_("settings.chrome.filter"),
					value: charName,
					children: [
						{ id: "all", label: $_("settings.chrome.allChars"), checked: !charFilter, onselect: pick(() => (charFilter = null)) },
						...hostOptions.map((c) => ({
							id: c.id,
							label: c.name,
							checked: charFilter === c.id,
							onselect: pick(() => (charFilter = c.id)),
						})),
					],
				},
				{
					label: $_("settings.chrome.sortBy"),
					value: SORT_LABEL[sortBy],
					children: [
						...SORT_KEYS.map((k) => ({ id: k, label: SORT_LABEL[k], checked: sortBy === k, onselect: () => (sortBy = k) })),
						{ id: "desc", label: $_("settings.chrome.desc"), separator: true, checked: desc, onselect: () => (desc = true) },
						{ id: "asc", label: $_("settings.chrome.asc"), checked: !desc, onselect: () => (desc = false) },
					],
				},
				{
					label: $_("settings.chrome.display"),
					children: [
						{ id: "avatar", label: $_("settings.chrome.charImage"), checked: showAvatar, onselect: () => (showAvatar = !showAvatar) },
					],
				},
				{ label: $_("settings.chrome.resetDefault"), separator: true, disabled: !customized, onselect: resetView },
				{
					label: $_("settings.chrome.showAll"),
					disabled: !charFilter && shown >= unpinned.length,
					onselect: () => {
						charFilter = null;
						groupShown = {};
						shown = Number.MAX_SAFE_INTEGER;
					},
				},
			],
		};
	}

	function storyMenu(s: StorySummary, at: { x: number; y: number; align?: "start" | "end" }) {
		const title = s.title || $_("convCard.untitled");
		const items: MenuItem[] = [];
		if (onrename) {
			items.push({
				label: $_("settings.chrome.rename"),
				icon: Pencil,
				onselect: async () => {
					const t = await promptText({
						title: $_("settings.chrome.convTitle"),
						input: { value: s.title, placeholder: $_("settings.chrome.convTitle") },
						confirmLabel: $_("common.save"),
					});
					if (t?.trim()) onrename(s.id, t.trim());
				},
			});
		}
		if (onpin) {
			items.push({
				label: s.pinned ? $_("settings.chrome.unpin") : $_("settings.chrome.pin"),
				icon: s.pinned ? PinOff : Pin,
				onselect: () => onpin(s.id, !s.pinned),
			});
		}
		if (ondelete) {
			items.push({
				label: $_("common.delete"),
				icon: Trash2,
				danger: true,
				separator: items.length > 0,
				onselect: async () => {
					const ok = await confirmAction({
						title: $_("convCard.deleteTitle"),
						message: $_("convCard.deleteMsg", { values: { title } }),
						confirmLabel: $_("common.delete"),
						danger: true,
					});
					if (ok) ondelete(s.id);
				},
			});
		}
		if (!items.length) return;
		menu = { at, items, storyId: s.id };
	}

	function openRowMenu(e: MouseEvent, s: StorySummary) {
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		storyMenu(s, { x: r.right, y: r.bottom + 4, align: "end" });
	}

	function rightClick(e: MouseEvent, s: StorySummary) {
		if (!onrename && !onpin && !ondelete) return;
		e.preventDefault();
		storyMenu(s, { x: e.clientX, y: e.clientY });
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

{#snippet row(s: StorySummary, depth: number)}
	<ConvCard
		story={s}
		host={hostOf(hostIdOf(s), s)}
		{depth}
		{showAvatar}
		selected={isSelected(s.id)}
		expanded={menuFor === s.id}
		onopen={() => openStory(s.id)}
		oncontextmenu={(e) => rightClick(e, s)}
		onmenu={onrename || onpin || ondelete ? (e) => openRowMenu(e, s) : undefined}
	/>
{/snippet}

{#snippet tools(hostId: string | null = charFilter, groupName?: string)}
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
	<IconButton label={$_("sidebar.viewOptions")} size="sm" onclick={viewMenu}>
		<ListFilter />
	</IconButton>
	{#if oncreate}
		<IconButton label={groupName ? $_("settings.chrome.newConvFor", { values: { name: groupName } }) : $_("scene.newStoryAria")}
			size="sm" onclick={() => oncreate(hostId && hostId !== "__none__" ? hostId : undefined)}>
			<Plus />
		</IconButton>
	{/if}
	{#if onclose}
		<IconButton label={$_("scene.closeListAria")} size="sm" onclick={onclose}>
			<PanelLeft />
		</IconButton>
	{/if}
{/snippet}

<aside class="sidebar sc-sidebar" aria-label={resolvedAriaLabel} style:--sidebar-width="{layout.sidebarWidth}px">
	{#if showNav}
		<nav aria-label={$_("settings.chrome.navAria")}>
			{#each navItems as it (it.page)}
				<button
					type="button"
					class="item"
					class:on={navPage === it.page}
					aria-current={navPage === it.page ? "page" : undefined}
					onclick={() => openNav(it.page)}
				>
					<it.icon /><span>{it.label}</span>
				</button>
			{/each}
		</nav>
	{/if}

	<div class="lists">
		{#if pinned.length}
			<div class="pinnedList">
				<button
					type="button"
					class="group head"
					aria-expanded={pinnedOpen}
					onclick={() => (pinnedOpen = !pinnedOpen)}
				>
					{$_("sidebar.pinned")}<ChevronDown class={pinnedOpen ? "" : "rot"} />
				</button>
				{#if pinnedOpen}
					<ul class="pinned">
						{#each pinned as s (s.id)}{@render row(s, 0)}{/each}
					</ul>
				{/if}
			</div>
		{/if}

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

		{#if group !== "character" || !sections.length}
			<div class="listbar">
				<button
					type="button"
					class="group head"
					aria-expanded={recentOpen}
					title={charFilter ? charName : ""}
					onclick={() => (recentOpen = !recentOpen)}
				>
					<span class="gn">{charFilter ? charName : $_("sidebar.recentChats")}</span><ChevronDown class={recentOpen ? "" : "rot"} />
				</button>
				<span class="sp"></span>
				{@render tools()}
			</div>
		{/if}

		{#if group === "character" || recentOpen}
			<ul class="tree">
				{#if group === "character"}
					{#each sections as sec, i (sec.id)}
						{@const n = limitOf(sec.id)}
						<li class="grp" class:first={i === 0}>
							<div class="gh">
								<button
									type="button"
									class="group head"
									aria-expanded={!folded.has(`g:${sec.id}`)}
									title={$_("settings.chrome.sectionCountTitle", { values: { name: sec.name, count: sec.list.length } })}
									onclick={() => toggleFold(`g:${sec.id}`)}
								>
									<span class="gn">{sec.name}</span><ChevronDown class={folded.has(`g:${sec.id}`) ? "rot" : ""} />
								</button>
								<span class="sp"></span>
								<span class="tools">{@render tools(sec.id, i === 0 ? undefined : sec.name)}</span>
							</div>
							{#if !folded.has(`g:${sec.id}`)}
								<ul class="gl">
									{#each sec.list.slice(0, n) as s (s.id)}{@render row(s, 0)}{/each}
									{#if sec.list.length > n}
										<li>
											<button
												type="button"
												class="show-more"
												onclick={() => (groupShown[sec.id] = (groupShown[sec.id] ?? shown) + PAGE)}
											>
												{$_("settings.chrome.showMore")}
												<small>{$_("settings.chrome.remainingCount", { values: { count: sec.list.length - n } })}</small>
											</button>
										</li>
									{/if}
								</ul>
							{/if}
						</li>
					{/each}
					{#if !sections.length}<li class="empty">{$_("scene.noStories")}</li>{/if}
				{:else}
					{#each rootsShown as s (s.id)}{@render row(s, 0)}{/each}
					{#if !rootsShown.length}
						<li class="empty">{$_("scene.noStories")}</li>
					{:else if unpinned.length > rootsShown.length}
						<li>
							<button type="button" class="show-more" onclick={() => (shown += PAGE)}>
								{$_("settings.chrome.showMore")}
								<small>{$_("settings.chrome.remainingCount", { values: { count: unpinned.length - rootsShown.length } })}</small>
							</button>
						</li>
					{/if}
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

{#if menu}
	<ContextMenu at={menu.at} items={menu.items} label={$_("settings.chrome.chatMenuAria")} onclose={() => (menu = null)} />
{/if}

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
	.grp {
		margin-top: var(--space-2);
	}
	.grp.first {
		margin-top: var(--space-3);
	}
	.gh {
		position: sticky;
		top: 0;
		z-index: 2;
		display: flex;
		align-items: center;
		gap: 2px;
		padding: 2px 0;
		background: var(--bg);
	}
	.gh :global(button:focus-visible) {
		outline-offset: -2px;
	}
	.lists ul.gl {
		padding: 0;
		overflow: visible;
	}
	.tools {
		display: inline-flex;
		opacity: 0;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.grp.first .tools,
	.grp:hover .tools,
	.grp:focus-within .tools {
		opacity: 1;
	}
	@media (hover: none) {
		.tools {
			opacity: 1;
		}
	}
	.listbar .group.head,
	.gh .group.head {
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
	.pinnedList {
		display: flex;
		flex-direction: column;
		padding: 0 var(--space-2);
		margin-top: var(--space-2);
	}
	.pinnedList .group.head {
		padding: 0 0 0 var(--space-1);
	}
	.pinnedList ul.pinned {
		padding: 0;
	}
	.pinnedList :global(.open) {
		padding: 0 var(--space-2) 0 0;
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
		.item {
			height: var(--touch-target);
		}
	}
</style>
