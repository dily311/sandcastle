<script lang="ts">
	import { sceneStore } from "$/features/scene/sceneStore.svelte";
	import { _ } from "svelte-i18n";
	import { avatarColor } from "$shared/ui/avatarColor";
	import { Camera, ChevronRight, Ellipsis, ImagePlus, MessageSquarePlus, Move, Pencil, Plus, Star, StarOff, Trash2, Upload, UserRound, Users, X as XIcon } from "@lucide/svelte";
	import type { AvatarFit, CharacterStats_Serialize as CharacterStats } from "$/ipc/bindings";
	import { Avatar, AvatarEditorDialog, Badge, Button, ContextMenu, EmptyState, IconButton, ImageLibraryDialog, ItemCard, ListToolbar, Pager, SelectBar, ShowMore, Spinner, SplitButton, type MenuItem } from "$shared/ui";
	import { dropPaths, drops, extOf, storeFile } from "$/app/drop.svelte";
	import { nav } from "$/app/nav.svelte";
	import { layout } from "$/app/layout.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { CARD_FILES, IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { fileSrc } from "$shared/ipc/file";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { absolute, relative } from "$shared/time";
	import RichText from "$/features/scene/RichText.svelte";
	import CharacterCastTab from "$/features/cast/CharacterCastTab.svelte";
	import { invokeListCharacterCast, type CastMember } from "$/features/cast/cast.svelte";
	import CharacterEditor from "./CharacterEditor.svelte";
	import CharacterGallery from "./CharacterGallery.svelte";
	import { fillNames } from "./format";
	import { library, type Character } from "./library.svelte";

	let {
		charId,
		edit = false,
		onStartStory,
	}: {
		charId?: string;
		edit?: boolean;
		onStartStory?: (charId: string) => void;
	} = $props();

	$effect(() => {
		if (!library.loaded) void library.load();
	});

	function open(cid: string) {
		void nav.go({ page: "character", charId: cid });
	}
	function openStory(storyId: string) {
		void nav.go({ page: "scene", storyId });
	}
	function startStory(cid: string) {
		if (onStartStory) onStartStory(cid);
		else void nav.go({ page: "scene" });
	}

	let query = $state("");
	let filter = $state("all");
	let sort = $state("recent");
	let selecting = $state(false);
	let picked = $state<Set<string>>(new Set());
	$effect(() => {
		if (!selecting) picked = new Set();
	});
	const nameOrder = new Intl.Collator("ko");
	const allTags = $derived([...new Set(library.characters.flatMap((c) => c.tags))].sort((a, b) => a.localeCompare(b, "ko")));
	const FILTERS = $derived([
		{ value: "all", label: $_("characterPage.filterAll", { values: { count: library.characters.length } }) },
		{ value: "fav", label: $_("characterPage.filterFav") },
		{ value: "chat", label: $_("characterPage.filterChat") },
		{ value: "nochat", label: $_("characterPage.filterNoChat") },
		...allTags.map((t) => ({ value: `tag:${t}`, label: `#${t}` })),
	]);
	const SORTS = $derived([
		{ value: "recent", label: $_("characterPage.sortRecent") },
		{ value: "name", label: $_("characterPage.sortName") },
		{ value: "new", label: $_("characterPage.sortNew") },
	]);
	const list = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const pass = (c: Character) =>
			filter === "all" ||
			(filter === "fav" && c.favorite) ||
			(filter === "chat" && library.storiesOfCharacter(c.id).length > 0) ||
			(filter === "nochat" && library.storiesOfCharacter(c.id).length === 0) ||
			(filter.startsWith("tag:") && c.tags.includes(filter.slice(4)));
		const rows = library.characters.filter(
			(c) => pass(c) && (!q || c.name.toLowerCase().includes(q) || c.tags.some((t) => t.toLowerCase().includes(q))),
		);
		const by =
			sort === "name"
				? (a: Character, b: Character) => nameOrder.compare(a.name, b.name)
				: sort === "new"
					? (a: Character, b: Character) => (b.createdAt ?? 0) - (a.createdAt ?? 0)
					: (a: Character, b: Character) =>
							Number(b.favorite) - Number(a.favorite) ||
							(b.updatedAt ?? 0) - (a.updatedAt ?? 0) ||
							nameOrder.compare(a.name, b.name);
		return [...rows].sort(by);
	});

	const charPager = new Pager();
	$effect(() => {
		void query;
		void filter;
		void sort;
		charPager.reset();
	});

	function pickChar(id: string) {
		const next = new Set(picked);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		picked = next;
	}
	async function removePicked() {
		const ids = [...picked];
		if (!ids.length) return;
		const ok = await confirmAction({
			title: $_("characterPage.deleteTitle"),
			message: $_("characterPage.deleteManyMsg", {
				values: { chars: ids.length, convs: new Set(ids.flatMap((id) => library.storiesOfCharacter(id).map((s) => s.id))).size },
			}),
			confirmLabel: $_("characterPage.deleteCountBtn", { values: { count: ids.length } }),
			danger: true,
		});
		if (!ok) return;
		selecting = false;
		await Promise.allSettled(ids.map((id) => call(commands.deleteCharacter(id), { source: "character" })));
		await Promise.all([library.load(), sceneStore.load()]);
	}

	function plain(html: string) {
		if (!/<[a-z][\s\S]*>/i.test(html)) return html;
		const withBreaks = html.replace(/<br\s*\/?>/gi, "\n").replace(/<\/(p|div|h\d|li)>/gi, "\n");
		const doc = new DOMParser().parseFromString(withBreaks, "text/html");
		return (doc.body.textContent ?? "").replace(/\n{3,}/g, "\n\n").trim();
	}

	let coverPickerOpen = $state(false);
	async function setCoverPath(id: string, path: string | null) {
		const saved = await call(commands.setCharacterCover(id, path), { source: "character" });
		const c = library.character(id);
		if (c) c.cover = saved.cover;
	}
	async function uploadCover(id: string) {
		const [path] = await pickFiles([IMAGE_FILES], false);
		if (!path) return;
		coverPickerOpen = false;
		await setCoverPath(id, path);
	}
	$effect(() => {
		const c = character;
		if (!coverPickerOpen || !c) return;
		return dropPaths({
			priority: 20,
			label: $_("characterPage.dropCoverLabel"),
			hint: $_("charEditor.dropAvatarHint"),
			multiple: false,
			onpaths: async ([path]) => {
				if (!path) return;
				coverPickerOpen = false;
				await setCoverPath(c.id, path);
			},
		});
	});

	let positioning = $state(false);
	let coverY = $state(50);
	let dragFrom: { y: number; start: number } | null = null;
	function startPosition(y: number) {
		coverY = y;
		positioning = true;
	}
	function onCoverDown(e: PointerEvent) {
		if (!positioning) return;
		if ((e.target as Element).closest("button")) return;
		dragFrom = { y: e.clientY, start: coverY };
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}
	function onCoverMove(e: PointerEvent) {
		if (!positioning || !dragFrom) return;
		const h = (e.currentTarget as HTMLElement).clientHeight || 200;
		coverY = Math.min(100, Math.max(0, dragFrom.start - ((e.clientY - dragFrom.y) / h) * 100));
	}
	async function finishPosition(id: string) {
		positioning = false;
		dragFrom = null;
		await call(commands.setCharacterCoverPosition(id, Math.round(coverY)), { source: "character" });
		const c = library.character(id);
		if (c) c.coverY = Math.round(coverY);
	}

	let avatarDialogOpen = $state(false);
	async function saveAvatar(id: string, r: { path: string | null; fit: AvatarFit | null }) {
		const current = library.character(id);
		if (!current) return;
		if (r.path !== current.avatar) {
			const saved = await call(commands.setCharacterAvatar(id, r.path), { source: "character" });
			current.avatar = saved.avatar;
			current.avatarFit = saved.avatarFit;
		}
		if (r.path) {
			await call(commands.setAvatarFit("character", id, r.fit), { source: "character" });
			current.avatarFit = r.fit;
		}
	}

	const firstLine = (s: string) => s.split("\n").find((l) => l.trim())?.trim() ?? "";

	function overviewText(ch: Character) {
		const raw = ch.creatorNotes?.trim() ? ch.creatorNotes : ch.description;
		const persona = library.persona(ch.defaultPersonaId) ?? library.persona(library.defaultPersonaId) ?? library.personas[0];
		return plain(fillNames(raw, { char: ch.name, user: persona?.name }));
	}

	async function importPaths(paths: string[]) {
		if (!paths.length) return;
		let importedCount = 0;
		for (const p of paths) {
			try {
				await call(commands.importFilePath(p), { source: "character" });
				importedCount++;
			} catch {
				// handled by IPC client
			}
		}
		if (importedCount > 0) {
			await library.load();
			toasts.success($_("chatExtra.importedToast"));
		}
	}

	async function importFiles() {
		await importPaths(await pickFiles([CARD_FILES], true));
	}

	const DROP_EXT = ["png", "json", "charx"];
	$effect(() =>
		drops.register({
			label: $_("characterPage.importJobGroup"),
			hint: $_("characterPage.dropListHint"),
			accept: (f) => DROP_EXT.includes(extOf(f)),
			ondrop: async (files) => importPaths(await Promise.all(files.map((f) => storeFile(f)))),
		}),
	);

	async function createCharacter() {
		const name = await promptText({
			title: $_("characterPage.newTitle"),
			message: $_("characterPage.newMsg"),
			input: { value: "", placeholder: $_("characterPage.namePlaceholder") },
			confirmLabel: $_("characterPage.createBtn"),
		});
		if (!name?.trim()) return;
		const c = await call(
			commands.createCharacter({
				name: name.trim(),
				description: "",
				alternateDescriptions: [],
				alternateFirstMessage: [],
				worldInfoIds: [],
				tags: [],
				favorite: false,
			}),
			{ source: "character" },
		);
		library.characters = [...library.characters, c];
		open(c.id);
	}

	const character = $derived(library.character(charId));
	const relatedStories = $derived(charId ? library.storiesOfCharacter(charId) : []);
	let tab: "overview" | "recent" | "cast" | "gallery" | "stats" = $state("overview");

	let castMembers = $state<CastMember[]>([]);
	async function loadCast() {
		const id = charId;
		if (!id) {
			castMembers = [];
			return;
		}
		try {
			const list = await call(invokeListCharacterCast(id), { source: "cast", silent: true });
			if (id === charId) castMembers = Array.isArray(list) ? list : [];
		} catch {
			if (id === charId) castMembers = [];
		}
	}
	$effect(() => {
		void charId;
		void loadCast();
	});
	$effect(() => {
		if (tab === "cast" && !castMembers.length) tab = "overview";
	});

	let stats = $state<CharacterStats | null>(null);
	let statsFor = "";
	$effect(() => {
		const id = charId;
		if (tab !== "stats") {
			statsFor = "";
			return;
		}
		if (!id || statsFor === id) return;
		statsFor = id;
		stats = null;
		void call(commands.getCharacterStats(id, -new Date().getTimezoneOffset()), { source: "character" })
			.then((s) => {
				if (charId === id) stats = s;
			})
			.catch(() => (statsFor = ""));
	});
	const DAYS = $derived([
		$_("characterPage.days.0"),
		$_("characterPage.days.1"),
		$_("characterPage.days.2"),
		$_("characterPage.days.3"),
		$_("characterPage.days.4"),
		$_("characterPage.days.5"),
		$_("characterPage.days.6"),
	]);
	function duration(sec: number) {
		const h = Math.floor(sec / 3600);
		const m = Math.round((sec % 3600) / 60);
		return h ? $_("characterPage.durationHm", { values: { h, m } }) : $_("characterPage.durationM", { values: { m } });
	}

	let more = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const moreItems = $derived.by((): MenuItem[] => {
		const c = character;
		if (!c) return [];
		return [
			{ label: $_("characterPage.changeAvatarAria"), icon: Camera, onselect: () => (avatarDialogOpen = true) },
			{ label: c.favorite ? $_("characterPage.unfavMenu") : $_("characterPage.favMenu"), icon: c.favorite ? StarOff : Star, onselect: () => void toggleFavorite(c) },
			{ label: $_("characterPage.copyToPersonaMenu"), icon: UserRound, separator: true, onselect: () => void toPersona(c) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void removeCharacter(c) },
		];
	});

	async function toPersona(c: Character) {
		const p = await call(commands.copyCharacterToPersona(c.id), { source: "character" });
		library.personas = [...library.personas, p];
		toasts.show({
			tone: "success",
			message: $_("characterPage.copiedPersonaToast", { values: { name: p.name } }),
			action: { label: $_("characterPage.openBtn"), run: () => void nav.go({ page: "persona", personaId: p.id }) },
		});
	}
	async function toggleFavorite(c: Character) {
		await call(commands.toggleFavoriteCharacter(c.id, !c.favorite), { source: "character" });
		c.favorite = !c.favorite;
	}

	let cardMenu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[] } | null>(null);
	function openCardMenu(e: MouseEvent, c: Character) {
		e.preventDefault();
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const stories = library.storiesOfCharacter(c.id);
		cardMenu = {
			at: e.type === "contextmenu" ? { x: e.clientX, y: e.clientY } : { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				...(stories.length
					? [{ label: $_("characterPage.continueConvMenu", { values: { title: stories[0].title || $_("scene.untitledStory") } }), icon: MessageSquarePlus, onselect: () => openStory(stories[0].id) }]
					: []),
				{ label: $_("characterPage.newConvMenu"), icon: Plus, onselect: () => startStory(c.id) },
				{ label: c.favorite ? $_("characterPage.removeFavMenu") : $_("characterPage.favMenu"), icon: c.favorite ? StarOff : Star, separator: true, onselect: () => void toggleFavorite(c) },
				{ label: $_("characterPage.editMenu"), icon: Pencil, onselect: () => void nav.go({ page: "character", charId: c.id, edit: true }) },
				{ label: $_("characterPage.copyToPersonaMenu"), icon: UserRound, onselect: () => void toPersona(c) },
				{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => void removeCharacter(c, false) },
			],
		};
	}

	async function removeCharacter(c: Character, leave = true) {
		const ok = await confirmAction({
			title: $_("characterPage.deleteTitle"),
			message: $_("characterPage.deleteOneMsg", { values: { name: c.name, convs: library.storiesOfCharacter(c.id).length } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (!ok) return;
		if (leave) void nav.replace({ page: "character" });
		await call(commands.deleteCharacter(c.id), { source: "character" });
		toasts.success($_("settings.more.deletedToast"));
		await Promise.all([library.load(), sceneStore.load()]);
	}

	const tabItems = $derived([
		{ value: "overview" as const, label: $_("characterPage.tabOverview") },
		{ value: "recent" as const, label: $_("characterPage.tabChats", { values: { count: relatedStories.length } }) },
		...(castMembers.length > 0 ? [{ value: "cast" as const, label: $_("characterPage.tabCast", { values: { count: castMembers.length } }) }] : []),
		{ value: "gallery" as const, label: $_("characterPage.tabGallery") },
		{ value: "stats" as const, label: $_("characterPage.tabStats") },
	]);
</script>

{#if !library.loaded}
	<div class="center"><Spinner /></div>
{:else if charId && character && edit}
	{#key character.id}
		<CharacterEditor {character} />
	{/key}
{:else if charId && character}
	<div class="detail">
		<!-- svelte-ignore a11y_no_static_element_interactions -->
		<div
			class="banner"
			class:has-cover={!!character.cover}
			class:no-cover={!character.cover}
			class:mobile-empty={!character.cover && !positioning && layout.narrow}
			class:positioning
			style:background-image={character.cover ? `url("${fileSrc(character.cover)}")` : undefined}
			style:background-position-y={character.cover ? `${positioning ? coverY : (character.coverY ?? 50)}%` : undefined}
			onpointerdown={onCoverDown}
			onpointermove={onCoverMove}
			onpointerup={() => (dragFrom = null)}
		>
			{#if positioning}
				<div class="cover-hint">{$_("characterPage.coverHint")}</div>
				<div class="cover-tools on">
					<Button size="sm" variant="secondary" onclick={() => (positioning = false)}>{$_("common.cancel")}</Button>
					<Button size="sm" variant="primary" onclick={() => void finishPosition(character.id)}>{$_("characterPage.doneBtn")}</Button>
				</div>
			{:else if !layout.narrow}
				<div class="cover-tools" class:on={!character.cover}>
					<Button size="sm" variant="secondary" onclick={() => (coverPickerOpen = true)}>{#snippet icon()}<ImagePlus />{/snippet}{character.cover ? $_("characterPage.changeCover") : $_("characterPage.addCover")}</Button>
					{#if character.cover}
						<Button size="sm" variant="secondary" onclick={() => startPosition(character.coverY ?? 50)}>{#snippet icon()}<Move />{/snippet}{$_("characterPage.adjustPosition")}</Button>
						<Button size="sm" variant="secondary" onclick={() => void setCoverPath(character.id, null)}>{#snippet icon()}<XIcon />{/snippet}{$_("characterPage.removeCover")}</Button>
					{/if}
				</div>
			{/if}
		</div>
		<header class="profile" class:no-cover={!character.cover}>
			{#if fileSrc(character.avatar)}
				<button
					type="button"
					class="portrait zoomable"
					aria-label={$_("msgItem.viewAvatarAria", { values: { name: character.name } })}
					onclick={() => {
						const src = fileSrc(character.avatar);
						if (src) imageViewer.open({ src, name: character.name });
					}}
				>
					<Avatar name={character.name} src={fileSrc(character.avatar)} fit={character.avatarFit} color={character.color} size={96} shape="rect" />
				</button>
			{:else}
				<div class="portrait">
					<Avatar name={character.name} src={null} fit={character.avatarFit} color={character.color} size={96} shape="rect" />
				</div>
			{/if}
			<div class="profile-info">
				<div class="ident">
					<h1>{character.name}</h1>
				</div>
				<div class="cta">
					<Button variant="primary" onclick={() => (relatedStories[0] ? openStory(relatedStories[0].id) : startStory(character.id))}>
						{#snippet icon()}<MessageSquarePlus />{/snippet}
						{relatedStories.length ? $_("characterPage.continueChat") : $_("characterPage.startChat")}
					</Button>
					{#if relatedStories.length}
						<Button size="sm" variant="ghost" onclick={() => startStory(character.id)}>{$_("characterPage.newConvMenu")}</Button>
					{/if}
					<Button size="sm" variant="ghost" onclick={() => void nav.go({ page: "character", charId: character.id, edit: true })}>
						{#snippet icon()}<Pencil />{/snippet}
						{$_("characterPage.editMenu")}
					</Button>
					<IconButton
						label={$_("characterPage.moreAria")}
						size="sm"
						onclick={(e) => {
							const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
							more = { x: r.right, y: r.bottom + 4, align: "end" };
						}}><Ellipsis /></IconButton
					>
				</div>
			</div>
		</header>
		<ContextMenu at={more} items={moreItems} label={$_("characterPage.charMenuAria")} onclose={() => (more = null)} />
		<ImageLibraryDialog
			open={coverPickerOpen}
			value={character.cover}
			allowNone
			title={character.cover ? $_("characterPage.changeCover") : $_("characterPage.addCover")}
			onupload={() => void uploadCover(character.id)}
			onpick={(p) => void setCoverPath(character.id, p)}
			onclose={() => (coverPickerOpen = false)}
		/>
		<AvatarEditorDialog
			open={avatarDialogOpen}
			name={character.name}
			path={character.avatar}
			color={character.color}
			fit={character.avatarFit}
			onclose={() => (avatarDialogOpen = false)}
			onsave={(r) => saveAvatar(character.id, r)}
		/>

		<div
			class="tabs"
			role="tablist"
			aria-label={$_("characterPage.tabsAria")}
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
			{#if tab === "overview"}
				{#if character.creatorNotes?.trim() || character.description.trim()}
					<div class="intro"><RichText text={overviewText(character)} /></div>
				{:else}
					<p class="none">{$_("characterPage.noIntro")} · <button type="button" class="link" onclick={() => void nav.go({ page: "character", charId: character.id, edit: true })}>{$_("characterPage.writeInEdit")}</button></p>
				{/if}
			{:else if tab === "cast"}
				<CharacterCastTab characterId={character.id} members={castMembers} onchange={loadCast} />
			{:else if tab === "gallery"}
				<CharacterGallery charId={character.id} />
			{:else if tab === "stats"}
				{#if !stats}
					<p class="none"><Spinner /></p>
				{:else}
					{@const weekdayNums = (stats.weekdays ?? []).map((n) => n ?? 0)}
					{@const max = Math.max(1, ...weekdayNums)}
					<dl class="stats">
						<div><dt>{$_("characterPage.statTime")}</dt><dd>{duration(stats.chatSeconds ?? 0)}</dd></div>
						<div><dt>{$_("characterPage.statConvs")}</dt><dd>{$_("characterPage.statConvsVal", { values: { count: stats.conversations ?? 0 } })}</dd></div>
						<div><dt>{$_("characterPage.statMsgs")}</dt><dd>{$_("characterPage.statMsgsVal", { values: { count: (stats.messages ?? 0).toLocaleString() } })}</dd></div>
						{#if stats.firstAt}<div><dt>{$_("characterPage.statFirst")}</dt><dd title={absolute(stats.firstAt)}>{relative(stats.firstAt)}</dd></div>{/if}
					</dl>
					<div class="week" role="img" aria-label={$_("characterPage.weekAria", { values: { summary: DAYS.map((d, i) => `${d} ${weekdayNums[i] ?? 0}`).join(", ") } })}>
						{#each weekdayNums as n, i (i)}
							<div class="day">
								<div class="bar-track">
									<span class="bar" style:height="{(n / max) * 100}%" title={$_("characterPage.weekBarTitle", { values: { day: DAYS[i], count: n } })}>
										<span class="bar-val">{n}</span>
									</span>
								</div>
								<small>{DAYS[i]}</small>
							</div>
						{/each}
					</div>
					<p class="faint-note">{$_("characterPage.statNote")}</p>
				{/if}
			{:else}
				<ul class="recent">
					{#each relatedStories as s (s.id)}
						<li class="recent-row">
							<button type="button" class="row-main" onclick={() => openStory(s.id)}>
								<span>
									<span class="row-title"><b>{s.title || $_("scene.untitledStory")}</b></span>
									{#if s.persona}<small>{library.persona(s.persona)?.name ?? s.persona}</small>{/if}
								</span>
								<ChevronRight />
							</button>
						</li>
					{:else}
						<li class="none">{$_("characterPage.noConvsYet")}</li>
					{/each}
				</ul>
			{/if}
		</div>
	</div>
{:else if charId}
	<EmptyState title={$_("characterPage.notFoundTitle")} description={$_("characterPage.notFoundDesc")}>
		{#snippet action()}<Button onclick={() => void nav.replace({ page: "character" })}>{$_("characterPage.toList")}</Button>{/snippet}
	</EmptyState>
{:else}
	<div class="page">
		<header class="head">
			<div class="title-wrap">
				<h1>{$_("nav.character")}</h1>
			</div>
			<ListToolbar bind:query bind:filter bind:sort bind:selecting placeholder={$_("characterPage.searchPlaceholder")} filters={FILTERS} sorts={SORTS} canSelect={!!library.characters.length}>
				<SplitButton label={$_("common.create")} onclick={createCharacter} menuLabel={$_("common.import")} items={[{ label: $_("characterPage.importFiles"), icon: Upload, onselect: () => void importFiles() }]} />
			</ListToolbar>
		</header>
		{#if selecting}<SelectBar count={picked.size} onall={() => (picked = new Set(list.map((c) => c.id)))} onclear={() => (picked = new Set())} ondelete={removePicked} onclose={() => (selecting = false)} />{/if}
		{#if !library.characters.length}
			<EmptyState title={$_("characterPage.emptyTitle")} description={$_("characterPage.emptyDesc")}>
				{#snippet icon()}<Users />{/snippet}
				{#snippet action()}
					<Button onclick={createCharacter}>{$_("common.create")}</Button>
					<Button variant="secondary" onclick={() => void importFiles()}>{#snippet icon()}<Upload />{/snippet}{$_("characterPage.importFiles")}</Button>
				{/snippet}
			</EmptyState>
		{:else}
			<div class="grid">
				{#each charPager.take(list) as ch (ch.id)}
					{@const stories = library.storiesOfCharacter(ch.id)}
					{@const cardImg = fileSrc(ch.avatar) ?? fileSrc(ch.cover)}
					{@const imgPos = ch.avatar && ch.avatarFit ? `${ch.avatarFit.x ?? 50}% ${ch.avatarFit.y ?? 50}%` : !ch.avatar && ch.cover ? `center ${ch.coverY ?? 50}%` : undefined}
					{@const summary = firstLine(ch.description)}
					{@const selected = picked.has(ch.id)}
					<ItemCard
						title={ch.name}
						desc={summary || null}
						image={cardImg}
						ratio="3 / 4"
						imagePosition={imgPos}
						tint={avatarColor(ch.name, ch.color)}
						{selecting}
						{selected}
						onclick={() => (selecting ? pickChar(ch.id) : open(ch.id))}
						oncontextmenu={(e) => openCardMenu(e, ch)}
					>
						{#snippet fallback()}
							<Avatar name={ch.name} color={ch.color} size={80} />
						{/snippet}
						{#snippet titleAfter()}
							{#if ch.favorite}<Star size={13} fill="currentColor" />{/if}
						{/snippet}
						{#snippet menu()}
							<IconButton label={$_("characterPage.itemMenuAria", { values: { title: ch.name } })} size="sm" onclick={(e) => openCardMenu(e, ch)}><Ellipsis /></IconButton>
						{/snippet}
						{#snippet badges()}
							{#each ch.tags.slice(0, 3) as t (t)}<Badge>#{t}</Badge>{/each}
							{#if stories.length}<Badge>{$_("characterPage.convCountBadge", { values: { count: stories.length } })}</Badge>{/if}
						{/snippet}
					</ItemCard>
				{:else}
					<p class="none">{$_("characterPage.noResults")}</p>
				{/each}
				<ShowMore pager={charPager} total={list.length} />
			</div>
		{/if}
	</div>
{/if}
{#if cardMenu}<ContextMenu at={cardMenu.at} items={cardMenu.items} label={$_("characterPage.charMenuAria")} sheet onclose={() => (cardMenu = null)} />{/if}

<style>
	.center {
		display: grid;
		place-items: center;
		height: 100%;
	}
	.page {
		--selectbar-max: var(--page-wide);
		height: 100%;
		overflow: auto;
		padding: var(--space-6) var(--space-8);
	}
	.head {
		display: flex;
		flex-direction: row;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-4);
		flex-wrap: wrap;
		max-width: var(--page-wide);
		margin: 0 auto var(--space-5);
	}
	.title-wrap {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
	}
	.head h1 {
		white-space: nowrap;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(180px, 45%), 1fr));
		gap: var(--space-3);
		max-width: var(--page-wide);
		margin: 0 auto;
	}
	.detail {
		height: 100%;
		overflow: auto;
	}
	.banner {
		position: relative;
		height: 200px;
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
	.banner.has-cover {
		background-size: cover;
		background-position: center;
		background-repeat: no-repeat;
	}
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
	.banner.positioning {
		cursor: ns-resize;
		touch-action: none;
		outline: 2px dashed var(--accent);
		outline-offset: -2px;
	}
	.cover-hint {
		position: absolute;
		left: 50%;
		bottom: var(--space-3);
		transform: translateX(-50%);
		padding: 4px 12px;
		border-radius: var(--radius-full);
		background: rgb(0 0 0 / 0.55);
		color: #fff;
		font-size: var(--text-xs);
		pointer-events: none;
	}
	@media (hover: none) {
		.cover-tools {
			opacity: 1;
		}
	}
	.portrait {
		position: relative;
		display: inline-flex;
		padding: 0;
		border: none;
		background: none;
		border-radius: var(--radius-md);
	}
	.portrait.zoomable {
		cursor: zoom-in;
	}
	.profile {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		gap: var(--space-4);
		align-items: end;
		max-width: var(--page-medium);
		margin: -48px auto 0;
		padding: 0 var(--space-6);
	}
	.profile.no-cover {
		margin-top: var(--space-2);
	}
	.portrait :global(.avatar) {
		border-radius: var(--radius-md);
		border: 1px solid var(--border);
		box-shadow: none;
		overflow: hidden;
	}
	.profile-info {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: var(--space-3);
		min-width: 0;
		margin-top: 56px;
		padding-bottom: var(--space-1);
	}
	.ident {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		max-width: 100%;
	}
	.cta {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: var(--space-1);
	}
	.stats {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
		gap: var(--space-3);
		margin: var(--space-5) 0 0;
	}
	.stats div {
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
	}
	.stats dt {
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.stats dd {
		margin: var(--space-1) 0 0;
		font-size: var(--text-lg);
		font-weight: 600;
	}
	.week {
		display: grid;
		grid-template-columns: repeat(7, 1fr);
		gap: var(--space-2);
		height: 160px;
		padding-top: 22px;
		margin-top: var(--space-5);
	}
	.day {
		display: flex;
		flex-direction: column;
		justify-content: flex-end;
		align-items: center;
		gap: var(--space-1);
		min-height: 0;
	}
	.bar-track {
		flex: 1;
		width: 100%;
		min-height: 0;
		display: flex;
		align-items: flex-end;
		justify-content: center;
	}
	.bar {
		position: relative;
		width: 60%;
		min-height: 2px;
		border-radius: var(--radius-sm) var(--radius-sm) 0 0;
		background: var(--accent);
	}
	.bar-val {
		position: absolute;
		bottom: 100%;
		left: 50%;
		transform: translateX(-50%);
		margin-bottom: 4px;
		color: var(--text-muted);
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.day small,
	.faint-note {
		color: var(--text-muted);
		font-size: var(--text-xs);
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
	.intro {
		margin-top: var(--space-5);
		line-height: 1.8;
	}
	.recent {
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
	.recent li + li {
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
		text-align: left;
		cursor: pointer;
	}
	.row-main:focus-visible {
		outline-offset: -2px;
	}
	.row-main > span {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.row-title {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.row-title b {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.recent small {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
	.row-main :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
		color: var(--text-faint);
	}
	.row-main:hover b {
		color: var(--accent-text);
	}
	.none {
		padding: var(--space-6);
		text-align: center;
		color: var(--text-faint);
	}
	.link {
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
	@media (max-width: 600px) {
		.page {
			padding: var(--space-4);
		}
	}
	.ident h1 {
		overflow-wrap: anywhere;
	}
	@media (max-width: 900px) {
		.head .title-wrap {
			display: none;
		}
		.head {
			justify-content: flex-end;
		}
		.profile.no-cover {
			margin-top: var(--space-4);
			align-items: flex-start;
		}
		.profile-info {
			width: 100%;
			margin-top: auto;
		}
		.ident {
			width: 100%;
		}
		.cta {
			width: 100%;
		}
		.tabs {
			padding: 0 var(--space-4);
		}
		.body {
			padding: 0 var(--space-4) var(--space-10);
		}
	}
</style>
