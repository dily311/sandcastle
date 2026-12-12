<script lang="ts">
	import { avatarColor } from "$shared/ui/avatarColor";
	import { chatImport } from "./chatImport.svelte";
	import { runWithStProgress } from "$app/syncProgress.svelte";
	import { _ } from "svelte-i18n";
	import { jobs, SKIPPED } from "$shared/stores/jobs.svelte";
	import { lastAt } from "$features/character/library.svelte";
	import { trashHint, trashedToast } from "$shared/trash";
	import { Camera, Copy, Folder, FolderTree, ImagePlus, LayoutGrid, List, Move, Pin, PinOff, X as XIcon, ChevronRight, Download, Ellipsis, Gamepad2, MessageSquarePlus, Pencil, Plus, Star, StarOff, Trash2, Upload, UserRound, Users } from "@lucide/svelte";
	import type { GameProject_Serialize as GameProject } from "$ipc/bindings";
	import { Avatar, Badge, Button, ContextMenu, ItemCard, ListToolbar, SelectBar, SplitButton, Dialog, EmptyState, IconButton, Spinner, ShowMore, Pager, type MenuItem } from "$shared/ui";
	import { nav } from "$app/nav.svelte";
	import { layout } from "$app/layout.svelte";
	import { titlebarMenu } from "$app/titlebarMenu.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { ImportConflictBatch, resolveCharacterPackConflict, resolveSillyTavernConflict } from "$shared/importConflict";
	import type { CharacterStats } from "$ipc/bindings";
	import { bookmarks, bookmarksOf } from "./bookmarks";
	import { IMAGE_FILES, PACK_FILES, ST_FILES, pickFiles, pickSavePath } from "$shared/ipc/dialog";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { confirmWithCheckbox, promptText } from "$shared/stores/confirm.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { absolute, relative } from "$shared/time";
	import ChatView from "./ChatView.svelte";
	import ReadView from "./ReadView.svelte";
	import CharacterEditor from "./CharacterEditor.svelte";
	import CharacterGallery from "./CharacterGallery.svelte";
	import CharacterCastTab from "$features/cast/CharacterCastTab.svelte";
	import type { CastMember_Serialize as CastMember } from "$ipc/bindings";
	import { library, type Character, type Conversation } from "./library.svelte";
	import { CONV_SORT_KEYS, CONV_SORT_LABEL, sortConversations, type ConvSortBy } from "./convSort";
	import { charActions, convActions } from "./actions";
	import { fillNames, toBlocks } from "./format";
	import { cgVariants, pickVariants } from "./cgVariants";
	import RichText from "./RichText.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { drops, extOf, storeFile } from "$app/drop.svelte";

	// 캐릭터 목록 → 캐릭터 상세 → 대화 상세 (대화 목록·폴더는 대화 상세의 왼쪽 사이드바)
	let { charId, convId, edit = false, msgId }: { charId?: string; convId?: string; edit?: boolean; msgId?: string } = $props();

	$effect(() => {
		if (!library.loaded) void library.load();
	});

	function open(cid: string, conv?: string, msgId?: string) {
		nav.go(conv ? { page: "character", charId: cid, convId: conv, ...(msgId ? { msgId } : {}) } : { page: "character", charId: cid });
	}

	// ---- 목록: 찾기 · 거르기 · 정렬 · 여러 개 삭제 (이미지·게임·로어북 목록과 같은 도구) ----
	let query = $state("");
	let filter = $state("all");
	let sort = $state("recent");
	let selecting = $state(false);
	let picked = $state<Set<string>>(new Set());
	$effect(() => {
		if (!selecting) picked = new Set();
	});
	const nameOrder = new Intl.Collator("ko");
	const lastActive = (id: string) => (library.convsOf(id)[0] ? lastAt(library.convsOf(id)[0]) : 0);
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
			(filter === "chat" && library.convsOf(c.id).length > 0) ||
			(filter === "nochat" && !library.convsOf(c.id).length) ||
			(filter.startsWith("tag:") && c.tags.includes(filter.slice(4)));
		// 정렬 열쇠는 한 번만 구한다 — 비교마다 대화 색인을 읽으면 캐릭터 1500개에서 60ms 넘게 걸렸다 (1-K-3, Q7)
		const rows = library.characters
			.filter((c) => pass(c) && (!q || c.name.toLowerCase().includes(q) || c.tags.some((t) => t.toLowerCase().includes(q))))
			.map((c) => ({ c, last: sort === "recent" ? lastActive(c.id) : 0 }));
		type Row = (typeof rows)[number];
		const by =
			sort === "name"
				? (a: Row, b: Row) => nameOrder.compare(a.c.name, b.c.name)
				: sort === "new"
					? (a: Row, b: Row) => b.c.createdAt - a.c.createdAt
					: (a: Row, b: Row) => Number(b.c.favorite) - Number(a.c.favorite) || b.last - a.last || nameOrder.compare(a.c.name, b.c.name);
		return rows.sort(by).map((r) => r.c);
	});
	// 나눠 그리기 (1-K-3): 거르기·정렬·찾기·캐릭터가 바뀌면 처음부터
	const charPager = new Pager();
	const convPager = new Pager();
	const markPager = new Pager();
	$effect(() => {
		void query;
		void filter;
		void sort;
		charPager.reset();
	});
	$effect(() => {
		void charId;
		void convQuery;
		void convFilter;
		void convSort;
		void convFolderId;
		void convFolderMode;
		convPager.reset();
	});
	$effect(() => {
		void charId;
		void markQuery;
		void markFilter;
		void markSort;
		markPager.reset();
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
		const convIds = library.conversations.filter((v) => ids.includes(v.characterId)).map((v) => v.id);
		const convs = convIds.length;
		const { confirmed, checked } = await confirmWithCheckbox({
			title: $_("characterPage.deleteTitle"),
			message: $_("characterPage.deleteManyMsg", { values: { chars: ids.length, convs } }),
			confirmLabel: $_("characterPage.deleteCountBtn", { values: { count: ids.length } }),
			danger: true,
			...(convs ? { checkbox: { label: $_("characterPage.deleteRelatedCheckbox", { values: { count: convs } }) } } : {}),
		});
		if (!confirmed) return;
		if (checked && !(await deleteRelatedChats(convIds))) return;
		selecting = false;
		// 파일 작업 대기열로 하나씩 (5-E-28). 요약 알림은 대기열이 한 번
		await Promise.allSettled(ids.map((id) => deleteJob(id, library.character(id)?.name ?? id)));
		await library.load();
	}
	/** 제작자 메모는 HTML이 섞여 올 때가 많음 → 태그를 빼고 글만 (스크립트 실행 없음) */
	function plain(html: string) {
		if (!/<[a-z][\s\S]*>/i.test(html)) return html;
		const withBreaks = html.replace(/<br\s*\/?>/gi, "\n").replace(/<\/(p|div|h\d|li)>/gi, "\n");
		const doc = new DOMParser().parseFromString(withBreaks, "text/html");
		return (doc.body.textContent ?? "").replace(/\n{3,}/g, "\n\n").trim();
	}
	// ---- 커버·아바타 바로 바꾸기 (편집 화면에 가지 않고) ----
	async function changeCover(id: string, remove = false) {
		let path: string | null = null;
		if (!remove) {
			[path] = await pickFiles([IMAGE_FILES], false);
			if (!path) return;
		}
		const saved = await call(commands.setCharacterCover(id, path), { source: "character" });
		const c = library.character(id);
		if (c) c.cover = saved.cover;
	}
	// 커버 위치 조절: 위아래로 끌어서 보일 부분을 고르고 "완료"로 저장
	let positioning = $state(false);
	let coverY = $state(50);
	let dragFrom: { y: number; start: number } | null = null;
	function startPosition(y: number) {
		coverY = y;
		positioning = true;
	}
	function onCoverDown(e: PointerEvent) {
		if (!positioning) return;
		// 완료·취소 버튼을 누른 것은 끌기가 아님 (포인터를 잡으면 버튼이 클릭을 못 받아 저장이 안 됐음)
		if ((e.target as Element).closest("button")) return;
		dragFrom = { y: e.clientY, start: coverY };
		(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
	}
	function onCoverMove(e: PointerEvent) {
		if (!positioning || !dragFrom) return;
		const h = (e.currentTarget as HTMLElement).clientHeight || 200;
		// 그림을 아래로 끌면 위쪽이 보인다 (값이 줄어듦)
		coverY = Math.min(100, Math.max(0, dragFrom.start - ((e.clientY - dragFrom.y) / h) * 100));
	}
	async function finishPosition(id: string) {
		positioning = false;
		dragFrom = null;
		await call(commands.setCharacterCoverPosition(id, Math.round(coverY)), { source: "character" });
		const c = library.character(id);
		if (c) c.coverY = Math.round(coverY);
	}

	async function changeAvatar(id: string) {
		const [path] = await pickFiles([IMAGE_FILES], false);
		if (!path) return;
		const saved = await call(commands.setCharacterAvatar(id, path), { source: "character" });
		const c = library.character(id);
		if (c) c.avatar = saved.avatar;
	}

	const firstLine = (s: string) => s.split("\n").find((l) => l.trim())?.trim() ?? "";

	// ---- 개요: 메시지와 같은 렌더링 (마크다운 줄·HTML·<cg>·{{char}}/{{user}}) ----
	// HTML 렌더링 플러그인이 꺼져 있으면 HTML 소개는 글만 뽑아 보인다 (스크립트 실행 없음)
	function overviewBlocks(ch: Character) {
		const raw = ch.creatorNotes?.trim() ? ch.creatorNotes : ch.description;
		const persona = library.persona(ch.defaultPersonaId) ?? library.persona("default") ?? library.personas[0];
		const text = fillNames(raw, { char: ch.name, user: persona?.name });
		return plugins.on("html") ? toBlocks(text, { rawHtml: true }) : toBlocks(plain(text));
	}

	async function importFiles() {
		await importPaths(await pickFiles([ST_FILES, PACK_FILES]));
	}
	/** 카드(PNG·JSON)·대화(.jsonl)·묶음(ZIP). 캐릭터 상세에서는 대화를 그 캐릭터에 붙임 */
	async function importPaths(paths: string[]) {
		// 채팅(.jsonl) 여럿은 진행 막대와 함께 한꺼번에 (한 개면 지금처럼)
		const chats = paths.filter((p) => p.toLowerCase().endsWith(".jsonl"));
		if (chats.length > 1) {
			await chatImport.run(chats, charId ?? null);
			paths = paths.filter((p) => !chats.includes(p));
		}
		if (!paths.length) return;
		const many = paths.length > 1;
		const batch = new ImportConflictBatch(paths.length);
		// 단일 파일이면 충돌 확인을 진행률 토스트 시작 전에 먼저 끝낸다
		let singleConflict: "keepBoth" | "overwrite" | undefined;
		if (!many) {
			const p = paths[0];
			const targetCharId = p.toLowerCase().endsWith(".jsonl") ? (charId ?? null) : null;
			const resolved = p.toLowerCase().endsWith(".zip")
				? await resolveCharacterPackConflict(p, { batch, remaining: 0 })
				: await resolveSillyTavernConflict(p, { characterId: targetCharId, batch, remaining: 0, source: "character" });
			if (!resolved) return;
			singleConflict = resolved;
		}
		let ok = 0;
		let failed = 0;
		await runWithStProgress(
			{
				kind: "import",
				initialPhase: "files",
				initialTotal: many ? paths.length : undefined,
				manualCounter: many,
				delayToastMs: many ? 0 : 150,
			},
			async (step) => {
				for (let i = 0; i < paths.length; i++) {
					const p = paths[i];
					const remaining = paths.length - i - 1;
					try {
						if (!p.toLowerCase().endsWith(".zip")) {
							const targetCharId = p.toLowerCase().endsWith(".jsonl") ? (charId ?? null) : null;
							const conflict = singleConflict ?? (await resolveSillyTavernConflict(p, { characterId: targetCharId, batch, remaining, source: "character" }));
							if (conflict) {
								await library.importSillyTavern(p, targetCharId, { conflict });
								ok++;
							}
						} else {
							const conflict = singleConflict ?? (await resolveCharacterPackConflict(p, { batch, remaining }));
							if (conflict) {
								const r = await call(commands.importCharacterPack(p, conflict), { source: "character" });
								toasts.success($_("characterPage.importedPackToast", { values: { chars: r.characters.length, convs: r.conversationCount } }));
								ok++;
							}
						}
					} catch {
						failed++;
					}
					if (many) step("files", i + 1, paths.length);
				}
			},
		);
		if (ok > 0) await library.load();
		if (many && (ok > 0 || failed > 0)) {
			const summary = `${$_("jobs.doneItem", { values: { name: $_("characterPage.importJobGroup"), ok } })}${failed ? $_("jobs.failedPart", { values: { count: failed } }) : ""}`;
			toasts.show({ tone: failed ? "warning" : "success", message: summary, source: $_("jobs.source") });
		}
	}
	const DROP_EXT = ["png", "json", "jsonl", "zip"];
	$effect(() =>
		drops.register({
			label: charId ? $_("characterPage.dropToChar", { values: { name: library.character(charId)?.name ?? $_("characterPage.dropCharDefault") } }) : $_("characterPage.importJobGroup"),
			hint: charId ? $_("characterPage.dropToCharHint") : $_("characterPage.dropListHint"),
			accept: (f) => DROP_EXT.includes(extOf(f)),
			ondrop: async (files) => importPaths(await Promise.all(files.map((f) => storeFile(f)))),
		}),
	);
	async function createCharacter() {
		const name = await promptText({ title: $_("characterPage.newTitle"), message: $_("characterPage.newMsg"), input: { value: "", placeholder: $_("characterPage.namePlaceholder") }, confirmLabel: $_("characterPage.createBtn") });
		if (!name) return;
		const c = await call(
			commands.createCharacter({ name, description: "", alternateDescriptions: [], alternateFirstMessage: [], worldInfoIds: [], tags: [], favorite: false }),
			{ source: "character" },
		);
		library.characters.push(c);
		open(c.id);
	}

	// ---- 상세 ----
	const character = $derived(library.character(charId));
	const overviewImages = $derived(
		charId
			? pickVariants(
					cgVariants(
						(library.images[charId] ?? []).map((i) => ({ key: i.key, src: imageSrc(i) ?? null, folder: i.folder })),
						!!appSetting.value?.cgGroupVariants,
						library.assetVersion[charId] ?? null,
					),
					charId,
				)
			: {},
	);
	$effect(() => {
		if (charId && !edit && !convId && !library.images[charId]) void library.loadImages(charId);
	});
	const recent = $derived(charId ? library.convsOf(charId) : []);
	let tab: "overview" | "recent" | "bookmarks" | "cast" | "gallery" | "stats" = $state("overview");
	// 다인봇 출연진 (M48-9): 출연진이 있으면 "출연진" 탭
	let castMembers = $state<CastMember[]>([]);
	async function loadCast() {
		const id = charId;
		const list = id ? await call(commands.listCharacterCast(id), { source: "cast", silent: true }).catch(() => []) : [];
		if (id === charId) castMembers = list;
	}
	$effect(() => {
		void charId;
		void loadCast();
	});
	$effect(() => {
		if (tab === "cast" && !castMembers.length) tab = "overview";
	});
	// 채팅 목록 보기: 목록 ↔ 카드 (M50-7, 이 기기에 기억)
	const CONV_VIEW_KEY = "sc.characterPage.convView";
	let convView = $state<"list" | "cards">(localStorage.getItem(CONV_VIEW_KEY) === "cards" ? "cards" : "list");
	function toggleConvView() {
		convView = convView === "cards" ? "list" : "cards";
		localStorage.setItem(CONV_VIEW_KEY, convView);
	}
	const convCover = (c: Conversation) => {
		const v = (c.meta as { cover?: unknown } | null)?.cover;
		return typeof v === "string" && v ? v : null;
	};
	async function setConvCover(c: Conversation, remove = false) {
		let path: string | null = null;
		if (!remove) {
			[path] = await pickFiles([IMAGE_FILES], false);
			if (!path) return;
		}
		await library.setCover(c.id, path);
	}
	// 채팅 목록 찾기·거르기·정렬·폴더 구분
	let convQuery = $state("");
	let convFilter = $state("all");
	let convSort = $state<ConvSortBy>("recent");
	let convFolderMode = $state<"folder" | "flat">("folder");
	let convFolderId = $state<string | null>(null);
	$effect(() => {
		void charId;
		convFolderId = null;
	});
	const convFolders = $derived(charId ? library.foldersOf(charId) : []);
	const convFolderMap = $derived(new Map(convFolders.map((f) => [f.id, f.name])));
	const useConvFolderTree = $derived(convFolderMode === "folder" && convFolders.length > 0 && !convQuery.trim() && convFilter === "all");
	const activeConvFolder = $derived(convFolderId ? convFolders.find((f) => f.id === convFolderId) ?? null : null);
	const CONV_FILTERS = $derived([
		{ value: "all", label: $_("characterPage.filterAll", { values: { count: recent.length } }) },
		{ value: "pinned", label: $_("characterPage.convFilterPinned") },
		{ value: "read", label: $_("characterPage.convFilterRead") },
		{ value: "chat", label: $_("characterPage.convFilterChat") },
		...convFolders.map((f) => ({ value: `folder:${f.id}`, label: f.name })),
	]);
	const CONV_SORTS = $derived(CONV_SORT_KEYS.map((k) => ({ value: k, label: CONV_SORT_LABEL[k] })));
	const filteredRecent = $derived.by(() => {
		const q = convQuery.trim().toLowerCase();
		const pass = (c: (typeof recent)[number]) =>
			convFilter === "all" ||
			(convFilter === "pinned" && !!c.pinned) ||
			(convFilter === "read" && !!c.readMode) ||
			(convFilter === "chat" && !c.readMode) ||
			(convFilter.startsWith("folder:") && c.folderId === convFilter.slice(7));
		return sortConversations(
			recent.filter((c) => pass(c) && (!q || c.title.toLowerCase().includes(q))),
			convSort,
			convSort !== "name",
		);
	});
	const convFolderCards = $derived.by(() =>
		convFolders.map((f) => {
			const items = filteredRecent.filter((c) => c.folderId === f.id);
			const thumb = items.map((c) => convCover(c)).find(Boolean) ?? null;
			return { folder: f, count: items.length, thumb };
		}),
	);
	const visibleRecent = $derived(
		useConvFolderTree ? filteredRecent.filter((c) => (convFolderId ? c.folderId === convFolderId : !c.folderId)) : filteredRecent,
	);
	// 북마크 탭: 이 캐릭터의 대화마다 남긴 북마크 (대화 meta, 새로 읽지 않음)
	const marks = $derived(recent.flatMap((c) => bookmarksOf(c).map((b) => ({ ...b, conv: c }))).sort((a, b) => b.createdAt - a.createdAt));
	let markQuery = $state("");
	let markFilter = $state("all");
	let markSort = $state("recent");
	const MARK_FILTERS = $derived.by(() => {
		const convsWithMarks = [...new Map(marks.map((m) => [m.conv.id, m.conv])).values()];
		return [
			{ value: "all", label: $_("characterPage.filterAll", { values: { count: marks.length } }) },
			...convsWithMarks.map((c) => ({ value: `conv:${c.id}`, label: c.title })),
		];
	});
	const MARK_SORTS = $derived([
		{ value: "recent", label: $_("characterPage.markSortRecent") },
		{ value: "oldest", label: $_("characterPage.markSortOldest") },
		{ value: "conv", label: $_("characterPage.markSortConv") },
	]);
	const filteredMarks = $derived.by(() => {
		const q = markQuery.trim().toLowerCase();
		const pass = (m: (typeof marks)[number]) =>
			markFilter === "all" || (markFilter.startsWith("conv:") && m.conv.id === markFilter.slice(5));
		const by =
			markSort === "oldest"
				? (a: (typeof marks)[number], b: (typeof marks)[number]) => a.createdAt - b.createdAt
				: markSort === "conv"
					? (a: (typeof marks)[number], b: (typeof marks)[number]) => a.conv.title.localeCompare(b.conv.title, "ko") || b.createdAt - a.createdAt
					: (a: (typeof marks)[number], b: (typeof marks)[number]) => b.createdAt - a.createdAt;
		return marks
			.filter((m) => pass(m) && (!q || m.text.toLowerCase().includes(q) || m.conv.title.toLowerCase().includes(q)))
			.sort(by);
	});
	$effect(() => {
		if (charId) {
			void library.loadFolders(charId);
		}
		convQuery = "";
		convFilter = "all";
		markQuery = "";
		markFilter = "all";
	});
	// 통계 탭: 누를 때만 읽는다 (5-E-12)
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
	const DAYS = $derived([$_("characterPage.days.0"), $_("characterPage.days.1"), $_("characterPage.days.2"), $_("characterPage.days.3"), $_("characterPage.days.4"), $_("characterPage.days.5"), $_("characterPage.days.6")]);
	function duration(sec: number) {
		const h = Math.floor(sec / 3600);
		const m = Math.round((sec % 3600) / 60);
		return h ? $_("characterPage.durationHm", { values: { h, m } }) : $_("characterPage.durationM", { values: { m } });
	}
	let starting = $state(false);
	async function newConversation(cid: string) {
		starting = true;
		try {
			open(cid, (await library.createConversation(cid)).id);
		} finally {
			starting = false;
		}
	}

	let more = $state<{ x: number; y: number; align?: "start" | "end" } | null>(null);
	const moreItems = $derived.by((): MenuItem[] => {
		const c = character;
		if (!c) return [];
		return [
			{ label: $_("characterPage.changeAvatarAria"), icon: Camera, onselect: () => changeAvatar(c.id) },
			{ label: c.favorite ? $_("characterPage.unfavMenu") : $_("characterPage.favMenu"), icon: c.favorite ? StarOff : Star, onselect: () => toggleFavorite(c) },
			{ label: $_("characterPage.copyToPersonaMenu"), icon: UserRound, separator: true, onselect: () => toPersona(c) },
			{ label: $_("characterPage.addToGameMenu"), icon: Gamepad2, onselect: () => openGamePick(c) },
			{ label: $_("characterPage.exportMenu"), icon: Download, separator: true, onselect: () => charActions.exportMenu(c) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => removeCharacter(c) },
		];
	});
	// 모바일 캐릭터 상세: 배너 조작 + ⋯ 메뉴를 타이틀바 EllipsisVertical 바텀 시트로 통합
	const mobileTitlebarItems = $derived.by((): MenuItem[] => {
		const c = character;
		if (!c) return [];
		const coverItems: MenuItem[] = [
			{ label: c.cover ? $_("characterPage.changeCover") : $_("characterPage.addCover"), icon: ImagePlus, separator: true, onselect: () => changeCover(c.id) },
			...(c.cover
				? [
						{ label: $_("characterPage.adjustPosition"), icon: Move, onselect: () => startPosition(c.coverY ?? 50) },
						{ label: $_("characterPage.removeCover"), icon: XIcon, onselect: () => changeCover(c.id, true) },
					]
				: []),
		];
		return [
			{ label: $_("characterPage.editMenu"), icon: Pencil, onselect: () => nav.go({ page: "character", charId: c.id, edit: true }) },
			{ label: $_("characterPage.changeAvatarAria"), icon: Camera, onselect: () => changeAvatar(c.id) },
			{ label: c.favorite ? $_("characterPage.unfavMenu") : $_("characterPage.favMenu"), icon: c.favorite ? StarOff : Star, onselect: () => toggleFavorite(c) },
			...coverItems,
			{ label: $_("characterPage.copyToPersonaMenu"), icon: UserRound, separator: true, onselect: () => toPersona(c) },
			{ label: $_("characterPage.addToGameMenu"), icon: Gamepad2, onselect: () => openGamePick(c) },
			{ label: $_("characterPage.exportMenu"), icon: Download, separator: true, onselect: () => charActions.exportMenu(c) },
			{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => removeCharacter(c) },
		];
	});
	$effect(() => {
		if (!layout.narrow || !charId || !character || convId || edit) return;
		return titlebarMenu.register(() => mobileTitlebarItems);
	});
	// ---- 복사: 원본은 그대로, 상대 쪽에 새로 만듦 ----
	async function toPersona(c: Character) {
		const p = await call(commands.copyCharacterToPersona(c.id), { source: "character" });
		library.personas = [...library.personas, p];
		toasts.show({ tone: "success", message: $_("characterPage.copiedPersonaToast", { values: { name: p.name } }), action: { label: $_("characterPage.openBtn"), run: () => nav.go({ page: "persona", personaId: p.id }) } });
	}
	let gamePick = $state<{ c: Character; games: GameProject[] } | null>(null);
	let gamePickOpen = $state(false);
	async function openGamePick(c: Character) {
		const games = await call(commands.gameList(), { source: "character" }).catch(() => []);
		if (!games.length) return toasts.info($_("characterPage.noGamesToast"));
		gamePick = { c, games };
		gamePickOpen = true;
	}
	async function toGame(g: GameProject) {
		if (!gamePick) return;
		await call(commands.copyCharacterToGame(gamePick.c.id, g.id), { source: "character" });
		gamePickOpen = false;
		toasts.success($_("characterPage.addedToGameToast", { values: { game: g.title, char: gamePick.c.name } }));
	}
	async function toggleFavorite(c: Character) {
		await call(commands.toggleFavoriteCharacter(c.id, !c.favorite), { source: "character" });
		c.favorite = !c.favorite;
	}
	// 목록 카드의 … 메뉴 (오른쪽 클릭도 같음)
	let cardMenu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[] } | null>(null);
	function openCardMenu(e: MouseEvent, c: Character) {
		e.preventDefault();
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		const convs = library.convsOf(c.id);
		cardMenu = {
			at: e.type === "contextmenu" ? { x: e.clientX, y: e.clientY } : { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				...(convs.length ? [{ label: $_("characterPage.continueConvMenu", { values: { title: convs[0].title } }), icon: MessageSquarePlus, onselect: () => open(c.id, convs[0].id) }] : []),
				{ label: $_("characterPage.newConvMenu"), icon: Plus, onselect: () => newConversation(c.id) },
				{ label: c.favorite ? $_("characterPage.removeFavMenu") : $_("characterPage.favMenu"), icon: c.favorite ? StarOff : Star, separator: true, onselect: () => toggleFavorite(c) },
				{ label: $_("characterPage.editMenu"), icon: Pencil, onselect: () => nav.go({ page: "character", charId: c.id, edit: true }) },
				{ label: $_("characterPage.exportMenu"), icon: Download, onselect: () => charActions.exportMenu(c) },
				{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => removeCharacter(c, false) },
			],
		};
	}
	function openConvMenu(e: MouseEvent, c: Conversation) {
		e.preventDefault();
		e.stopPropagation();
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		cardMenu = {
			at: e.type === "contextmenu" ? { x: e.clientX, y: e.clientY } : { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				{
					label: $_("characterPage.renameMenu"),
					icon: Pencil,
					onselect: async () => {
						const t = await promptText({ title: $_("characterPage.convNameTitle"), input: { value: c.title, placeholder: $_("characterPage.convNameTitle") }, confirmLabel: $_("common.save") });
						if (t?.trim()) await library.rename(c.id, t);
					},
				},
				{ label: c.pinned ? $_("characterPage.unpinMenu") : $_("characterPage.pinMenu"), icon: c.pinned ? PinOff : Pin, onselect: () => library.togglePin(c.id) },
				{
					label: $_("characterPage.duplicateMenu"),
					icon: Copy,
					onselect: async () => {
						const d = await library.duplicate(c.id);
						if (d) open(c.characterId, d.id);
					},
				},
				{ label: convCover(c) ? $_("characterPage.changeConvCover") : $_("characterPage.addConvCover"), icon: ImagePlus, separator: true, onselect: () => void setConvCover(c) },
				...(convCover(c) ? [{ label: $_("characterPage.removeConvCover"), icon: XIcon, onselect: () => void setConvCover(c, true) }] : []),
				{ label: $_("characterPage.exportMenu"), icon: Download, separator: true, onselect: () => convActions.exportMenu(c) },
				{ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: () => convActions.remove(c) },
			],
		};
	}
	async function copyMark(text: string) {
		await navigator.clipboard.writeText(text).then(
			() => toasts.show({ tone: "success", message: $_("characterPage.markCopiedToast"), log: false }),
			() => toasts.error($_("characterPage.copyFailedToast")),
		);
	}
	async function removeCharacter(c: Character, leave = true) {
		const convIds = library.conversations.filter((v) => v.characterId === c.id).map((v) => v.id);
		const n = convIds.length;
		const { confirmed, checked } = await confirmWithCheckbox({
			title: $_("characterPage.deleteTitle"),
			message: $_("characterPage.deleteOneMsg", { values: { name: c.name, extra: n ? $_("characterPage.deleteOneExtra", { values: { count: n } }) : "", hint: trashHint() } }),
			confirmLabel: $_("common.delete"),
			danger: true,
			...(n ? { checkbox: { label: $_("characterPage.deleteRelatedCheckbox", { values: { count: n } }) } } : {}),
		});
		if (!confirmed) return;
		if (checked && !(await deleteRelatedChats(convIds))) return;
		if (leave) nav.replace({ page: "character" });
		// 하나씩 빠르게 지워도 앞 것이 끝날 때까지 줄을 서서 기다린다 (5-E-28 — 전에는 "데이터베이스가 사용 중"으로 거절됨)
		const item = await deleteJob(c.id, c.name).catch(() => null);
		await library.load();
		if (item && item !== SKIPPED) trashedToast(item, () => library.load());
	}
	async function deleteRelatedChats(ids: string[]) {
		if (!ids.length) return true;
		const removed = await jobs.run(
			$_("settings.dataSec.deleteConvJob", { values: { count: ids.length } }),
			() => call(commands.deleteConversations(ids), { source: "character" }),
			{ group: $_("settings.dataSec.deleteConvGroup") },
		);
		return removed !== undefined;
	}
	/** 캐릭터 하나를 휴지통으로 — 파일 작업 대기열에서 */
	function deleteJob(id: string, name: string) {
		return jobs.add(name, () => call(commands.deleteCharacter(id), { source: "character" }), { group: $_("characterPage.deleteJobGroup") });
	}
	const tabItems = $derived([
		{ value: "overview" as const, label: $_("characterPage.tabOverview") },
		{ value: "recent" as const, label: $_("characterPage.tabChats", { values: { count: recent.length } }) },
		{ value: "bookmarks" as const, label: $_("characterPage.tabBookmarks", { values: { count: marks.length } }) },
		...(castMembers.length > 0 ? [{ value: "cast" as const, label: $_("characterPage.tabCast", { values: { count: castMembers.length } }) }] : []),
		{ value: "gallery" as const, label: $_("characterPage.tabGallery") },
		{ value: "stats" as const, label: $_("characterPage.tabStats") },
	]);
	$effect(() => {
		if (tab === "cast" && castMembers.length === 0) tab = "overview";
	});
</script>

{#if !library.loaded}
	<div class="center"><Spinner /></div>
{:else if charId && convId}
	<!-- 읽기 모드로 둔 대화는 읽기 화면 (5-E-6-2, ADR-031) -->
	{#if library.conversation(convId)?.readMode}
		<ReadView {charId} {convId} onopen={(id, m) => open(charId, id, m)} />
	{:else}
		<ChatView {charId} {convId} {msgId} onopen={(id, m) => open(charId, id, m)} />
	{/if}
{:else if charId && character && edit}
	{#key character.id}
		<CharacterEditor {character} />
	{/key}
{:else if charId && character}
	<div class="detail">
		<!-- svelte-ignore a11y_no_static_element_interactions (위치 조절은 끌기, 버튼으로 시작·끝) -->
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
					<Button size="sm" variant="primary" onclick={() => finishPosition(character.id)}>{$_("characterPage.doneBtn")}</Button>
				</div>
			{:else if !layout.narrow}
				<div class="cover-tools" class:on={!character.cover}>
					<Button size="sm" variant="secondary" onclick={() => changeCover(character.id)}>{#snippet icon()}<ImagePlus />{/snippet}{character.cover ? $_("characterPage.changeCover") : $_("characterPage.addCover")}</Button>
					{#if character.cover}
						<Button size="sm" variant="secondary" onclick={() => startPosition(character.coverY ?? 50)}>{#snippet icon()}<Move />{/snippet}{$_("characterPage.adjustPosition")}</Button>
						<Button size="sm" variant="secondary" onclick={() => changeCover(character.id, true)}>{#snippet icon()}<XIcon />{/snippet}{$_("characterPage.removeCover")}</Button>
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
					<Button variant="primary" loading={starting} onclick={() => (recent[0] ? open(character.id, recent[0].id) : newConversation(character.id))}>
						{#snippet icon()}<MessageSquarePlus />{/snippet}
						{recent.length ? $_("characterPage.continueChat") : $_("characterPage.startChat")}
					</Button>
					{#if recent.length}
						<Button size="sm" variant="ghost" disabled={starting} onclick={() => newConversation(character.id)}>{$_("characterPage.newConvMenu")}</Button>
					{/if}
					{#if !layout.narrow}
						<!-- 가장 자주 쓰는 편집은 ⋯ 밖에 (M96-2) -->
						<Button size="sm" variant="ghost" onclick={() => nav.go({ page: "character", charId: character.id, edit: true })}>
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
					{/if}
				</div>
			</div>
		</header>
		<ContextMenu at={more} items={moreItems} label={$_("characterPage.charMenuAria")} onclose={() => (more = null)} />
		<Dialog bind:open={gamePickOpen} title={$_("characterPage.addToGameMenu")} description={$_("characterPage.addToGameDesc")} size="sm">
			<ul class="games">
				{#each gamePick?.games ?? [] as g (g.id)}
					<li><button onclick={() => toGame(g)}><Gamepad2 /><span><b>{g.title}</b>{#if g.description}<small>{g.description}</small>{/if}</span></button></li>
				{/each}
			</ul>
		</Dialog>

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
					<div class="intro"><RichText blocks={overviewBlocks(character)} images={overviewImages} /></div>
				{:else}
					<p class="none">{$_("characterPage.noIntro")} · <button class="link" onclick={() => nav.go({ page: "character", charId: character.id, edit: true })}>{$_("characterPage.writeInEdit")}</button></p>
				{/if}
			{:else if tab === "bookmarks"}
				{#if marks.length}
					<div class="sub-toolbar">
						<ListToolbar bind:query={markQuery} bind:filter={markFilter} bind:sort={markSort} placeholder={$_("characterPage.markSearchPlaceholder")} filters={MARK_FILTERS} sorts={MARK_SORTS} />
					</div>
				{/if}
				<ul class="recent marks">
					{#each markPager.take(filteredMarks) as b (b.conv.id + b.id)}
						<li class="recent-row">
							<button class="row-main" onclick={() => nav.go({ page: "character", charId: character.id, convId: b.conv.id, msgId: b.messageId })}>
								<span><b class="mark-text">{b.text}</b><small>{b.conv.title} · {relative(b.createdAt)}</small></span>
								<ChevronRight />
							</button>
							<div class="row-acts">
								<IconButton size="sm" label={$_("characterPage.copyAria")} onclick={() => copyMark(b.text)}><Copy /></IconButton>
								<IconButton size="sm" variant="danger" label={$_("characterPage.removeMarkAria")} onclick={() => bookmarks.remove(b.conv, b.id)}><Trash2 /></IconButton>
							</div>
						</li>
					{:else}
						<li class="none">{marks.length ? $_("characterPage.noResults") : $_("characterPage.noMarksHint")}</li>
					{/each}
				</ul>
				<ShowMore pager={markPager} total={filteredMarks.length} />
			{:else if tab === "cast"}
				<CharacterCastTab characterId={character.id} members={castMembers} onchange={loadCast} />
			{:else if tab === "gallery"}
				<CharacterGallery charId={character.id} />
			{:else if tab === "stats"}
				{#if !stats}
					<p class="none"><Spinner /></p>
				{:else}
					{@const max = Math.max(1, ...stats.weekdays)}
					<dl class="stats">
						<div><dt>{$_("characterPage.statTime")}</dt><dd>{duration(stats.chatSeconds)}</dd></div>
						<div><dt>{$_("characterPage.statConvs")}</dt><dd>{$_("characterPage.statConvsVal", { values: { count: stats.conversations } })}</dd></div>
						<div><dt>{$_("characterPage.statMsgs")}</dt><dd>{$_("characterPage.statMsgsVal", { values: { count: stats.messages.toLocaleString() } })}</dd></div>
						{#if stats.firstAt}<div><dt>{$_("characterPage.statFirst")}</dt><dd title={absolute(stats.firstAt)}>{relative(stats.firstAt)}</dd></div>{/if}
					</dl>
					<div class="week" role="img" aria-label={$_("characterPage.weekAria", { values: { summary: DAYS.map((d, i) => `${d} ${stats?.weekdays[i] ?? 0}`).join(", ") } })}>
						{#each stats.weekdays as n, i (i)}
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
				{#if recent.length}
					<div class="sub-toolbar">
						<ListToolbar bind:query={convQuery} bind:filter={convFilter} bind:sort={convSort} placeholder={$_("characterPage.convSearchPlaceholder")} filters={CONV_FILTERS} sorts={CONV_SORTS}>
							{#if convFolders.length}
								<IconButton size="sm" label={convFolderMode === "folder" ? $_("imagesPage.viewAll") : $_("imagesPage.viewFolders")} active={convFolderMode === "folder"} onclick={() => (convFolderMode = convFolderMode === "folder" ? "flat" : "folder")}>
									{#if convFolderMode === "folder"}<FolderTree />{:else}<LayoutGrid />{/if}
								</IconButton>
							{/if}
							<IconButton size="sm" label={convView === "cards" ? $_("characterPage.viewList") : $_("characterPage.viewCards")} active={convView === "cards"} onclick={toggleConvView}>
								{#if convView === "cards"}<LayoutGrid />{:else}<List />{/if}
							</IconButton>
						</ListToolbar>
					</div>
				{/if}
				{#if useConvFolderTree}
					<div class="folder-toolbar">
						<nav class="crumb-nav" aria-label={$_("imagesPage.viewFolders")}>
							<button class="crumb-btn" class:cur={!convFolderId} onclick={() => (convFolderId = null)}>{$_("charGallery.defaultFolderOption")}</button>
							{#if activeConvFolder}
								<ChevronRight class="crumb-sep" />
								<button class="crumb-btn cur" onclick={() => (convFolderId = activeConvFolder.id)}>{activeConvFolder.name}</button>
							{/if}
						</nav>
					</div>
					{#if !convFolderId && convFolderCards.length}
						<div class="folder-grid">
							{#each convFolderCards as item (item.folder.id)}
								<button class="folder-card" onclick={() => (convFolderId = item.folder.id)}>
									<div class="folder-thumb">
										{#if item.thumb && fileSrc(item.thumb)}
											<img src={fileSrc(item.thumb)} alt="" loading="lazy" />
										{:else}
											<Folder />
										{/if}
									</div>
									<div class="folder-meta">
										<b title={item.folder.name}><Folder />{item.folder.name}</b>
										<small>{item.count}</small>
									</div>
								</button>
							{/each}
						</div>
					{/if}
				{/if}
				{#if convView === "cards" && visibleRecent.length}
					<!-- 카드 보기 (M50-7): 대화 커버(없으면 캐릭터 커버·아바타) -->
					<div class="conv-grid">
						{#each convPager.take(visibleRecent) as c (c.id)}
							{@const cover = convCover(c)}
							{@const folder = c.folderId && !useConvFolderTree ? convFolderMap.get(c.folderId) : undefined}
							<ItemCard
								title={c.title}
								meta={$_("characterPage.lastActiveMeta", { values: { when: relative(lastAt(c)), count: c.messageCount } })}
								image={fileSrc(cover) ?? fileSrc(character.cover) ?? fileSrc(character.avatar)}
								ratio="3 / 4"
								imagePosition={!cover && character.cover ? `center ${character.coverY ?? 50}%` : undefined}
								tint={avatarColor(character.name, character.color)}
								onclick={() => open(character.id, c.id)}
								oncontextmenu={(e) => openConvMenu(e, c)}
							>
								{#snippet fallback()}
									<Avatar name={character.name} color={character.color} size={48} />
								{/snippet}
								{#snippet titleAfter()}
									{#if c.pinned}<Pin size={13} />{/if}
								{/snippet}
								{#snippet badges()}
									{#if folder}<Badge>{folder}</Badge>{/if}
								{/snippet}
								{#snippet menu()}
									<IconButton size="sm" label={$_("characterPage.itemMenuAria", { values: { title: c.title } })} onclick={(e) => openConvMenu(e, c)}><Ellipsis /></IconButton>
								{/snippet}
							</ItemCard>
						{/each}
					</div>
				{:else if visibleRecent.length || !(useConvFolderTree && !convFolderId && convFolderCards.length)}
				<ul class="recent">
					{#each convPager.take(visibleRecent) as c (c.id)}
						{@const folder = c.folderId && !useConvFolderTree ? convFolderMap.get(c.folderId) : undefined}
						<li class="recent-row" oncontextmenu={(e) => openConvMenu(e, c)}>
							<button class="row-main" onclick={() => open(character.id, c.id)}>
								<span>
									<span class="row-title"><b>{c.title}</b>{#if c.pinned}<Pin size={13} />{/if}{#if folder}<Badge>{folder}</Badge>{/if}</span>
									<small title={absolute(lastAt(c))}>{$_("characterPage.lastActiveMeta", { values: { when: relative(lastAt(c)), count: c.messageCount } })}</small>
								</span>
								<ChevronRight />
							</button>
							<div class="row-acts">
								<IconButton size="sm" label={$_("characterPage.itemMenuAria", { values: { title: c.title } })} onclick={(e) => openConvMenu(e, c)}><Ellipsis /></IconButton>
							</div>
						</li>
					{:else}
						<li class="none">{recent.length ? $_("characterPage.noResults") : $_("characterPage.noConvsYet")}</li>
					{/each}
				</ul>
				{/if}
				<ShowMore pager={convPager} total={visibleRecent.length} />
			{/if}
		</div>
	</div>
{:else if charId}
	<EmptyState title={$_("characterPage.notFoundTitle")} description={$_("characterPage.notFoundDesc")}>
		{#snippet action()}<Button onclick={() => nav.replace({ page: "character" })}>{$_("characterPage.toList")}</Button>{/snippet}
	</EmptyState>
{:else}
	<div class="page">
		<header class="head">
			<div class="title-wrap">
				<h1>{$_("nav.character")}</h1>
			</div>
			<ListToolbar bind:query bind:filter bind:sort bind:selecting placeholder={$_("characterPage.searchPlaceholder")} filters={FILTERS} sorts={SORTS} canSelect={!!library.characters.length}>
				<SplitButton label={$_("common.create")} onclick={createCharacter} menuLabel={$_("common.import")} items={[{ label: $_("characterPage.importFiles"), icon: Upload, onselect: importFiles }]} />
			</ListToolbar>
		</header>
		{#if selecting}<SelectBar count={picked.size} onall={() => (picked = new Set(list.map((c) => c.id)))} onclear={() => (picked = new Set())} ondelete={removePicked} onclose={() => (selecting = false)} />{/if}
		{#if !library.characters.length}
			<EmptyState title={$_("characterPage.emptyTitle")} description={$_("characterPage.emptyDesc")}>
				{#snippet icon()}<Users />{/snippet}
				{#snippet action()}
					<Button onclick={createCharacter}>{$_("common.create")}</Button>
					<Button variant="secondary" onclick={importFiles}>{#snippet icon()}<Upload />{/snippet}{$_("characterPage.importFiles")}</Button>
				{/snippet}
			</EmptyState>
		{:else}
			<div class="grid">
				{#each charPager.take(list) as ch (ch.id)}
					{@const convs = library.convsOf(ch.id)}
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
							{#if convs.length}<Badge>{$_("characterPage.convCountBadge", { values: { count: convs.length } })}</Badge>{/if}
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
		/* 좁은 화면: 도구 줄이 제목 아래로 내려감 (제목이 "캐릭/터"처럼 잘리지 않게) */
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
	.sub-toolbar {
		display: flex;
		justify-content: flex-end;
		margin-top: var(--space-3);
	}
	/* 커버 버튼은 마우스를 올리거나 키보드로 갔을 때 (터치 화면은 늘 보임) */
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
	.mark-text {
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
		font-weight: 500;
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
	.folder-toolbar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		margin-top: var(--space-3);
	}
	.crumb-nav {
		display: flex;
		align-items: center;
		gap: 4px;
		flex-wrap: wrap;
		min-width: 0;
	}
	.crumb-nav :global(.crumb-sep) {
		width: 14px;
		height: 14px;
		color: var(--text-faint);
	}
	.crumb-btn {
		border: none;
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		padding: 2px 6px;
		border-radius: var(--radius-sm);
		cursor: pointer;
	}
	.crumb-btn:hover {
		background: var(--bg-sunken);
		color: var(--text);
	}
	.crumb-btn.cur {
		color: var(--text);
		font-weight: 600;
	}
	.folder-grid {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: var(--space-3);
		margin-top: var(--space-3);
	}
	.folder-card {
		display: flex;
		flex-direction: column;
		padding: 0;
		text-align: left;
		font: inherit;
		color: inherit;
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
		cursor: pointer;
		transition: border-color 0.15s ease;
	}
	.folder-card:hover {
		border-color: var(--accent);
	}
	.folder-thumb {
		aspect-ratio: 16 / 10;
		background: var(--bg-sunken);
		display: grid;
		place-items: center;
		overflow: hidden;
		color: var(--text-faint);
	}
	.folder-thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}
	.folder-meta {
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2) var(--space-3);
		min-width: 0;
	}
	.folder-meta b {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: var(--text-sm);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.folder-meta b :global(svg) {
		width: 15px;
		height: 15px;
		flex: none;
		color: var(--accent);
	}
	.folder-meta small {
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.conv-grid {
		display: grid;
		grid-template-columns: repeat(4, minmax(0, 1fr));
		gap: var(--space-3);
		margin-top: var(--space-3);
	}
	@media (max-width: 720px) {
		.folder-grid,
		.conv-grid {
			grid-template-columns: repeat(2, minmax(0, 1fr));
		}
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
	.row-acts {
		display: flex;
		align-items: center;
		gap: 2px;
		flex: none;
	}
	.none {
		padding: var(--space-6);
		text-align: center;
		color: var(--text-faint);
	}
	.games {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.games button {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.games button:hover {
		background: var(--surface-hover);
	}
	.games :global(svg) {
		width: 18px;
		height: 18px;
		color: var(--text-muted);
	}
	.games span {
		display: flex;
		flex-direction: column;
	}
	.games small {
		color: var(--text-muted);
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
	/* 휴대폰 폭: 좌우 여백을 홈과 같게 줄여 도구 줄(찾기·거르기·정렬·선택 + 새로 만들기)이 한 줄에 들어가게 */
	@media (max-width: 600px) {
		.page {
			padding: var(--space-4);
		}
	}
	/* 좁은 화면: 프사·이름·버튼을 세로(column)로 쌓고, 목록 페이지 제목은 타이틀바와 중복이므로 숨김 */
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
