<script lang="ts">
	import { _ } from "svelte-i18n";
	import { nav } from "$app/nav.svelte";
	import { openConversation } from "$app/openConversation";
	import { library } from "./library.svelte";
	import { castStore } from "./castStore.svelte";
	import { ArrowLeftRight, Bookmark, BookmarkX, ChevronDown, ChevronLeft, ChevronRight, Copy, Eye, EyeOff, FileSearch, GitBranch, ImagePlus, ImageUp, Languages, Pencil, RefreshCw, Square, Trash2, UserRound, Volume2, Sparkles, PenLine, ChevronsDownUp, ChevronsUpDown, Ellipsis, IdCard } from "@lucide/svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { drawMessage, generatedImagesOf, generateSpeech, hasSpeech, speak, speech, voices, translateMessage, translationOf } from "$shared/stores/aiTools.svelte";
	import { Badge, Button, ContextMenu, IconButton, ProviderIcon, Textarea, type MenuItem, Avatar } from "$shared/ui";
	import { onCurrentSwipe, type ChatBookmark } from "./bookmarks";
	import { findTextRange, paintBookmarks, MARK_COLORS, type MarkColor } from "./highlight";
	import { absolute, relative } from "$shared/time";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { imageViewer } from "$shared/stores/imageViewer.svelte";
	import { estimateTokens } from "$shared/token";
	import { theme } from "$app/theme.svelte";
	import { toBlocks } from "./format";
	import RichText from "./RichText.svelte";
	import type { AvatarFit } from "$ipc/bindings";
	import TypingIndicator from "./TypingIndicator.svelte";
	import { metaOf, type ChatSession, type Message } from "./session.svelte";
	import { fileSrc, initGeneratedDir } from "$shared/ipc/file";
	import ImageLibraryDialog from "$shared/ui/ImageLibraryDialog.svelte";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles } from "$shared/ipc/dialog";
	import { layout } from "$app/layout.svelte";
	import PluginProcessNote from "$features/community/PluginProcessNote.svelte";
	import LintNote from "./LintNote.svelte";
	import { lintOf } from "./lint";
	import { pluginProcessOf } from "$features/community/postprocess";

	interface Props {
		/** 프로필 그림 (대화 설정에서 켰을 때만 넘어옴, null이면 이름 첫 글자) — 5-E-9 */
		avatar?: string | null;
		/** 프로필 그림 확대·위치 (5-E-17-3) */
		avatarFit?: AvatarFit | null;
		msg: Message;
		no: number;
		session: ChatSession;
		/** <cg>키</cg> → 이미지 주소 */
		images: Record<string, string>;
		isLast: boolean;
		onbranch: (m: Message) => void;
		onprompt: (m: Message) => void;
		/** 여러 개 고르기 모드 */
		selecting?: boolean;
		selected?: boolean;
		onselect?: (m: Message, on: boolean) => void;
		/** 이 메시지의 북마크 (본문에 형광펜으로 칠함) */
		marks?: ChatBookmark[];
		/** 북마크한 글을 이미지 카드로 */
		oncard?: (mark: ChatBookmark) => void;
		/** 형광펜 칠한 글을 눌러 지움 */
		onmarkremove?: (b: ChatBookmark) => void;
		/** 형광펜 칠한 글의 색 바꾸기 */
		onmarkcolor?: (b: ChatBookmark, color: MarkColor) => void;
		/** 읽기 화면 (5-E-6-2, ADR-031): 복사·접기·여기서 분기·있는 번역 보기·이미 만든 음성만 — 고치기·생성·새 번역·그리기 없음 */
		readonly?: boolean;
		/** 본문에서 숨길 상태창 정규식 출처 키 집합 (없으면 모든 상태창 표시를 숨김) */
		pinnedKeys?: ReadonlySet<string>;
	}
	let { msg, no, avatar, avatarFit = null, session, images, isLast, onbranch, onprompt, selecting = false, selected = false, onselect, marks = [], oncard, onmarkremove, onmarkcolor, readonly = false, pinnedKeys }: Props = $props();
	/** 소리 내어 읽기: 채팅에서는 본문의 따옴표 대사를 음성으로 만들어 둔다(재생은 대사를 눌러서). 읽기 화면은 이미 만든 음성 전체를 재생 */
	const say = () => (readonly ? speak(msg, translation && !showOriginal ? translation.text : msg.content, false, true) : void makeVoices());
	let voiceBusy = $state(false);

	const meta = $derived(metaOf(msg));
	/** 이 응답에서 인물이 실제로 보내 연결된 폰에 들어간 문자 (M127) */
	const deliveries = $derived(((msg.meta as { phoneDeliveries?: { conversationId: string; messageId: string; name: string }[] } | null)?.phoneDeliveries ?? []));
	function openDelivery(id: string) {
		const room = library.conversation(id);
		if (room) openConversation(room);
	}
	const isAi = $derived(msg.role === "assistant");
	const avatarShape = $derived(isAi ? theme.chat.charAvatarFrame : theme.chat.userAvatarFrame);
	const avatarFrameSrc = $derived(
		avatarShape === "custom"
			? fileSrc(isAi ? theme.chat.charAvatarFrameImage : theme.chat.userAvatarFrameImage)
			: null,
	);
	const live = $derived((session.live?.kind === "regenerate" || session.live?.kind === "continue") && session.live.targetId === msg.id ? session.live : null);
	// 번역이 있으면 번역문을 보여주고 "원문"으로 바꿔 볼 수 있다
	const translation = $derived(plugins.on("translate") ? translationOf(msg) : null);
	let showOriginal = $state(false);
	// 받는 중에는 응답 끝의 <image> 그림 프롬프트(이미지 자동 생성)를 숨긴다 (저장할 때 백엔드가 뺀다)
	/** 플러그인이 고친 메시지의 원문 보기 (6-D-4) */
	let pluginOriginal = $state(false);
	/** linter가 고친 메시지의 원문 보기 (3-B-3) */
	let lintOriginal = $state(false);
	const text = $derived(
		live
			? (live.kind === "continue" ? (session.display[msg.id] ?? live.base ?? "") : "") + live.text.replace(/<image>[\s\S]*?(<\/image>|$)/i, "")
			: translation && !showOriginal
				? translation.text
				: lintOriginal
					? (lintOf(msg)?.original ?? msg.content)
					: pluginOriginal
					? (pluginProcessOf(msg)?.original ?? msg.content)
					: (session.display[msg.id] ?? msg.content),
	);
	const drawn = $derived(plugins.on("imagegen") ? generatedImagesOf(msg) : []);
	let toolBusy = $state<"" | "translate" | "draw">("");
	async function translate() {
		if (translation) return void (showOriginal = !showOriginal);
		toolBusy = "translate";
		try {
			session.update(await translateMessage(msg));
			showOriginal = false;
		} finally {
			toolBusy = "";
		}
	}
	async function draw() {
		toolBusy = "draw";
		toasts.info($_("msgItem.drawingToast"));
		try {
			session.update(await drawMessage(msg));
		} finally {
			toolBusy = "";
		}
	}
	// 멀티 프로필 그림: 테마 설정에서 켰으면 `캐릭터이름: 대사`의 이름 부분을 아바타로 교체해 표시
	const conv = $derived(library.conversation(session.convId));
	const multi = $derived(theme.chat.showMultiCharAvatars);
	// `이름|감정: 대사`면 감정 그림 (5-F-2-4): 앱 캐릭터의 에셋 → 로어북 등장인물 그림 → 이름 첫 글자
	$effect(() => {
		if (!multi || !conv) return;
		castStore.ensure(conv.id, conv.characterId);
	});
	const speakerAvatar = $derived(multi && conv ? castStore.avatarOf(conv.id, conv.characterId) : undefined);
	/** AI가 바꾼 변수 (5-F-4-4) — 상태창·변수 플러그인이 켜졌을 때만 보인다 */
	const varChanges = $derived(plugins.on("status") ? (((msg.meta as { varChanges?: { key: string; from: string | null; to: string }[] } | null)?.varChanges) ?? []) : []);
	const blocks = $derived(toBlocks(text, { safeHtml: plugins.on("html"), speakers: multi, avatarOf: speakerAvatar }));
	const swipes = $derived(meta.swipes?.length ?? 0);
	const swipeId = $derived(meta.swipeId ?? 0);
	const model = $derived(meta.info?.model || undefined);
	const messageStyle = $derived(theme.chat.messageStyle ?? "document");
	const showAvatar = $derived(avatar !== undefined && avatarShape !== "none");
	const sideGutter = $derived((messageStyle === "bubble" || messageStyle === "messenger") && showAvatar);
	const gutterAvatarSize = $derived(layout.narrow ? 36 : 42);
	const reportedTokens = $derived(
		typeof meta.info?.outputTokens === "number"
			? meta.info.outputTokens
			: typeof meta.info?.tokens === "number"
				? meta.info.tokens
				: null,
	);
	const tokenExact = $derived(reportedTokens !== null && !live);
	const tokenCount = $derived(reportedTokens !== null && !live ? reportedTokens : estimateTokens(msg.content));
	const speakerLabel = $derived(msg.name ?? (isAi ? "AI" : $_("msgItem.meFallback")));
	/** 응답 길이 한도에서 끊긴 답 (5-E-20-6-6) */
	const truncated = $derived(["length", "max_tokens", "MAX_TOKENS"].includes(String((meta.info as { finishReason?: string } | undefined)?.finishReason ?? "")));

	// 접기: 화면에 보이는 것만 바꿈 (저장하지 않고 AI에게 보내는 글도 그대로).
	// 직접 접거나 펼치기 전에는 AI에게 숨긴 메시지만 접혀 있다
	let open = $state<boolean | null>(null);
	const folded = $derived(!live && (open === null ? !!meta.hidden : !open));
	function toggleFold() {
		open = folded;
	}
	const preview = $derived(text.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim().slice(0, 120));

	let editing = $state(false);
	let illustOpen = $state(false);
	async function uploadIllust() {
		const [path] = (await pickFiles([IMAGE_FILES], false)) ?? [];
		await addIllust(path);
	}
	async function addIllust(path?: string | null) {
		if (!path) return;
		// 보관함에는 에셋과 아바타도 있다. generated 밖의 파일만 복사해 파일명으로 참조한다.
		const dir = await initGeneratedDir();
		const parts = path.split(/[\\/]/);
		let name = parts.pop();
		if (!dir || parts.join("/") !== dir.replaceAll("\\", "/")) {
			const [img] = await call(commands.importGalleryImages([path]), { source: "chat" });
			name = img?.path.split(/[\\/]/).pop();
		}
		if (!name) return;
		illustOpen = false;
		await session.edit(msg, `${msg.content.trimEnd()}\n\n<illust>${name}</illust>`);
	}
	async function removeIllust(path: string) {
		let removed = false;
		const content = msg.content.replace(/<illust>\s*([^<]+?)\s*<\/illust>/gi, (tag, rawPath: string) => {
			if (!removed && rawPath.trim() === path) {
				removed = true;
				return "";
			}
			return tag;
		});
		if (removed) await session.edit(msg, content.replace(/\n{3,}/g, "\n\n").trimEnd());
	}
	// 터치 화면: 메시지를 누르면 도구 줄을 보이고, 다른 곳을 누르면 숨김
	let tapped = $state(false);
	let el: HTMLDivElement | undefined = $state();
	function tap(e: MouseEvent) {
		if (selecting) return onselect?.(msg, !selected);
		if (markClick(e)) return;
		if (quoteClick(e)) return;
		if (!layout.touch || editing) return;
		if ((e.target as Element).closest("button, a, input, textarea")) return;
		if (window.getSelection()?.toString()) return;
		tapped = !tapped;
	}
	$effect(() => {
		if (!tapped) return;
		const off = (e: PointerEvent) => !el?.contains(e.target as Node) && (tapped = false);
		window.addEventListener("pointerdown", off);
		return () => window.removeEventListener("pointerdown", off);
	});
	// 대사 눌러 듣기: 본문의 따옴표 대사(<q>)를 누르면 그 대사만 읽는다 (같은 대사를 다시 누르면 멈춤).
	// 누를 때만 만들고(읽기 화면은 이미 만든 음성만), 음성 키는 `메시지#q순번`이라 메시지 전체 읽기와 따로 논다
	const quoteKey = (i: number) => `${msg.id}#q${i}`;
	const quotesOf = (root: HTMLElement) => Array.from(root.querySelectorAll<HTMLElement>(".sc-msg-body q"));
	function quoteClick(e: MouseEvent): boolean {
		if (!plugins.on("tts") || editing || live || !el) return false;
		const q = (e.target as Element).closest("q");
		if (!q || q.closest("button, a")) return false;
		// 이미 만들어 둔 대사만 재생한다. 아직 없으면 클릭 동작을 붙이지 않는다.
		if (!q.classList.contains("voice-ready")) return false;
		if (window.getSelection()?.toString()) return false; // 글을 고르는 중
		const i = quotesOf(el).indexOf(q as HTMLElement);
		const line = q.textContent?.trim();
		if (i < 0 || !line) return false;
		e.stopPropagation();
		void speak({ id: quoteKey(i), content: line }, line, false, true);
		return true;
	}
	// 소리 내어 읽기: 이 메시지의 따옴표 대사를 모두 음성으로 만든다 (재생하지 않음 — 만든 뒤 대사를 눌러 듣는다)
	async function makeVoices() {
		if (voiceBusy || !el) return;
		const lines = quotesOf(el).map((q) => q.textContent?.trim() ?? "").filter(Boolean);
		if (!lines.length) return void toasts.info($_("msgItem.noQuotesToast"));
		voiceBusy = true;
		try {
			const n = await generateSpeech(lines);
			if (n > 0) toasts.show({ tone: "success", message: $_("msgItem.voiceMadeToast", { values: { count: n } }), log: false });
		} finally {
			voiceBusy = false;
		}
	}
	// 이미 음성이 만들어진 대사만 재생 가능하게 표시한다 ({@html}을 다시 그리면 다시 확인)
	$effect(() => {
		void blocks;
		void folded;
		void voices.version;
		const root = el;
		if (!root || !plugins.on("tts") || editing || live) return;
		let alive = true;
		const readyQuotes: HTMLElement[] = [];
		void Promise.all(
			quotesOf(root).map(async (q) => {
				if (!(await hasSpeech(q.textContent ?? "")) || !alive) return;
				q.classList.add("voice-ready");
				readyQuotes.push(q);
			}),
		);
		return () => {
			alive = false;
			for (const q of readyQuotes) q.classList.remove("voice-ready");
		};
	});
	// 읽고 있는 대사 표시 ({@html}을 다시 그리면 다시 칠함)
	$effect(() => {
		void blocks;
		void folded;
		const id = speech.messageId;
		const root = el;
		if (!root || !id?.startsWith(`${msg.id}#q`)) return;
		const q = quotesOf(root)[Number(id.slice(msg.id.length + 2))];
		q?.classList.add("speaking");
		return () => q?.classList.remove("speaking");
	});
	let draft = $state("");
	function startEdit() {
		draft = msg.content;
		editing = true;
	}
	async function saveEdit() {
		await session.edit(msg, draft);
		editing = false;
	}
	async function copy() {
		try {
			await navigator.clipboard.writeText(msg.content);
			toasts.show({ tone: "success", message: $_("msgItem.copiedToast"), log: false });
		} catch {
			toasts.error($_("msgItem.copyFailedToast"));
		}
	}
	async function chapter() {
		if (meta.chapter) return session.setChapter(msg, null);
		const t = await promptText({ title: $_("msgItem.startChapterTitle"), message: $_("msgItem.startChapterMsg", { values: { no } }), input: { value: "", placeholder: $_("msgItem.chapterPlaceholder") }, confirmLabel: $_("msgItem.createBtn") });
		if (t) await session.setChapter(msg, t);
	}
	/** 이번 생성에만 붙는 지시를 받아 다른 응답(스와이프)으로 다시 생성 */
	async function regenerateWith() {
		const t = await promptText({ title: $_("msgItem.regenWithTitle"), message: $_("msgItem.regenWithMsg"), input: { value: "", placeholder: $_("msgItem.regenWithPlaceholder") }, confirmLabel: $_("msgItem.regenBtn") });
		if (t?.trim()) await session.regenerate(true, t.trim());
	}
	// 북마크한 글을 본문에 형광펜으로 칠한다 (보고 있는 스와이프의 것만. 접히거나 고치는 중이면 칠하지 않음)
	$effect(() => {
		void text;
		void blocks;
		const list = marks.filter((b) => onCurrentSwipe(b, swipeId));
		const root = el;
		painted = root && !folded && !editing && list.length ? list.flatMap((b) => { const range = findTextRange(root, b.text); return range ? [{ b, range }] : []; }) : [];
		paintBookmarks(msg.id, painted.map((p) => ({ range: p.range, color: p.b.color })));
		return () => {
			painted = [];
			paintBookmarks(msg.id, []);
		};
	});
	let painted: { b: ChatBookmark; range: Range }[] = [];
	/** 형광펜 칠한 글을 누르면 북마크 메뉴 (글을 고르는 중이거나 버튼·링크 위면 아님) */
	let markMenuAt = $state<{ x: number; y: number; b: ChatBookmark } | null>(null);
	function markClick(e: MouseEvent): boolean {
		if (!painted.length || editing || live) return false;
		if ((e.target as Element).closest("button, a, input, textarea")) return false;
		if (window.getSelection()?.toString().trim()) return false;
		const pos = document.caretPositionFromPoint?.(e.clientX, e.clientY);
		const at = pos ? { node: pos.offsetNode, offset: pos.offset } : (() => { const r = document.caretRangeFromPoint?.(e.clientX, e.clientY); return r ? { node: r.startContainer, offset: r.startOffset } : null; })();
		if (!at) return false;
		// 끝 글자 뒤(경계)는 칠한 글이 아니므로 안쪽만
		const hit = painted.find((p) => p.range.comparePoint(at.node, at.offset) === 0 && !(at.node === p.range.endContainer && at.offset === p.range.endOffset));
		if (!hit) return false;
		markMenuAt = { x: e.clientX, y: e.clientY, b: hit.b };
		return true;
	}
	const markMenuItems = $derived<MenuItem[]>(
		markMenuAt
			? [
					{
						label: $_("msgItem.copyMenu"),
						icon: Copy,
						onselect: () =>
							navigator.clipboard.writeText(markMenuAt!.b.text ?? "").then(
								() => toasts.show({ tone: "success", message: $_("msgItem.copiedToast"), log: false }),
								() => toasts.error($_("msgItem.copyFailedToast")),
							),
					},
					{ label: $_("msgItem.makeCardMenu"), icon: IdCard, onselect: () => oncard?.(markMenuAt!.b) },
					{ label: $_("msgItem.deleteMarkMenu"), icon: BookmarkX, danger: true, onselect: () => onmarkremove?.(markMenuAt!.b) },
				]
			: [],
	);
	/** 형광펜 색 견본 줄 (북마크 메뉴 아래) */
	const markColorItems = $derived<MenuItem[]>(
		markMenuAt && onmarkcolor
			? MARK_COLORS.map((c) => ({
					id: c,
					label: $_(`msgItem.markColor.${c}`),
					swatch: c === "accent" ? "var(--accent)" : `var(--mark-${c})`,
					checked: (markMenuAt!.b.color ?? "accent") === c,
					onselect: () => onmarkcolor(markMenuAt!.b, c),
				}))
			: [],
	);

	// 오른쪽 클릭: 도구 줄의 동작을 전부 메뉴로 (긴 메시지에서 위로 올라가지 않고 쓰게)
	let menuAt = $state<{ x: number; y: number; align?: "start" | "end"; illustPath?: string } | null>(null);
	function openMenu(e: MouseEvent) {
		if (selecting || editing || live) return;
		if ((e.target as Element).closest("button, a, input, textarea")) return;
		// 글을 고른 채면 고른 글 메뉴(ChatView)가 뜬다
		if (window.getSelection()?.toString().trim()) return;
		e.preventDefault();
		const illust = (e.target as Element).closest<HTMLElement>(".sc-illust[data-illust-path]");
		menuAt = { x: e.clientX, y: e.clientY, illustPath: illust?.dataset.illustPath };
	}
	const menuItems = $derived.by<MenuItem[]>(() => {
		const sayItem: MenuItem = readonly
			? { label: speech.messageId === msg.id ? $_("msgItem.stopSpeak") : $_("msgItem.playAudio"), icon: speech.messageId === msg.id ? Square : Volume2, onselect: say }
			: { label: voiceBusy ? $_("msgItem.makingVoice") : $_("msgItem.readAloud"), icon: Volume2, disabled: voiceBusy, onselect: say };
		if (readonly) {
			const ro: MenuItem[] = [
				{ label: $_("msgItem.copyMenu"), icon: Copy, onselect: copy },
				{ label: folded ? $_("msgItem.expand") : $_("msgItem.collapse"), icon: folded ? ChevronsUpDown : ChevronsDownUp, onselect: toggleFold },
				{ label: $_("msgItem.branchReadMenu"), icon: GitBranch, separator: true, onselect: () => onbranch(msg) },
			];
			if (translation) ro.push({ label: showOriginal ? $_("msgItem.showTrans") : $_("msgItem.showOrig"), icon: Languages, onselect: () => (showOriginal = !showOriginal) });
			if (plugins.on("tts")) ro.push(sayItem);
			return ro;
		}
		const out: MenuItem[] = [
			{ label: $_("msgItem.copyMenu"), icon: Copy, onselect: copy },
			{ label: $_("msgItem.editMenu"), icon: Pencil, onselect: startEdit },
			{ label: $_("msgItem.addIllustMenu"), icon: ImageUp, onselect: () => (illustOpen = true) },
			{ label: folded ? $_("msgItem.expand") : $_("msgItem.collapse"), icon: folded ? ChevronsUpDown : ChevronsDownUp, onselect: toggleFold },
			{ label: $_("msgItem.branchHere"), icon: GitBranch, separator: true, onselect: () => onbranch(msg) },
			{ label: meta.chapter ? $_("msgItem.removeChapter") : $_("msgItem.startChapterTitle"), icon: meta.chapter ? BookmarkX : Bookmark, onselect: chapter },
			{ label: meta.hidden ? $_("msgItem.showToAi") : $_("msgItem.hideFromAi"), icon: meta.hidden ? Eye : EyeOff, onselect: () => session.setHidden(msg, !meta.hidden) },
		];
		if (menuAt?.illustPath) out.splice(3, 0, { label: $_("msgItem.deleteIllustMenu"), icon: Trash2, danger: true, onselect: () => void removeIllust(menuAt!.illustPath!) });
		if (isAi && isLast) {
			const swipeList = meta.swipes ?? [];
			const swipeChildren: MenuItem[] = [
				{ id: "swipe-prev", label: $_("msgItem.prevSwipeAria"), icon: ChevronLeft, disabled: swipeId === 0 || session.busy, onselect: () => session.swipe(msg, -1) },
				{
					id: "swipe-next",
					label: swipeId >= swipes - 1 ? $_("msgItem.newSwipeAria") : $_("msgItem.nextSwipeAria"),
					icon: ChevronRight,
					disabled: session.busy,
					onselect: () => session.swipe(msg, 1),
				},
				...(swipeList.length > 1
					? swipeList.map((s, idx) => {
							const snippet = s.content.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim().slice(0, 28);
							return {
								id: `swipe-${idx}`,
								label: snippet ? `${idx + 1}. ${snippet}` : `#${idx + 1}`,
								checked: idx === swipeId,
								disabled: session.busy,
								separator: idx === 0,
								onselect: () => session.swipeTo(msg, idx),
							};
						})
					: []),
			];
			out.push(
				{ label: $_("msgItem.swipeMenu"), icon: ArrowLeftRight, value: `${swipeId + 1} / ${Math.max(swipes, 1)}`, separator: true, children: swipeChildren },
				{ label: $_("msgItem.regenFresh"), icon: RefreshCw, disabled: session.busy, onselect: () => session.regenerate(false) },
				{ label: $_("msgItem.regenWithTitle"), icon: Sparkles, disabled: session.busy, onselect: regenerateWith },
			);
		}
		if (isAi) out.push({ label: $_("msgItem.viewPrompt"), icon: FileSearch, separator: !(isAi && isLast), onselect: () => onprompt(msg) });
		if (!isAi && msg.role === "user" && library.personas.length > 0) {
			const sender = (msg.meta as { sender?: { id?: string; name?: string } } | null)?.sender;
			const curPersonaId = sender?.id ?? null;
			const nameCounts = new Map<string, number>();
			for (const p of library.personas) {
				const k = p.name.trim().toLowerCase();
				nameCounts.set(k, (nameCounts.get(k) ?? 0) + 1);
			}
			const personaChildren: MenuItem[] = library.personas.map((p) => {
				const isDup = (nameCounts.get(p.name.trim().toLowerCase()) ?? 0) > 1;
				const desc = p.description?.replace(/\s+/g, " ").trim();
				const hint = p.alias?.trim() || (isDup && desc ? (desc.length > 22 ? `${desc.slice(0, 22)}…` : desc) : undefined);
				return {
					id: `persona-${p.id}`,
					label: p.name,
					value: hint,
					avatar: { name: p.name, src: fileSrc(p.avatar), fit: p.avatarFit, color: p.color || null },
					checked: curPersonaId === p.id,
					onselect: async () => {
						if (curPersonaId === p.id) return;
						await session.setMessagePersona(msg, p.id);
						toasts.show({ tone: "success", message: $_("msgItem.personaSwitchedToast", { values: { name: p.name } }), log: false });
					},
				};
			});
			const curPersona = curPersonaId ? library.persona(curPersonaId) : undefined;
			out.push({
				id: "switch-persona",
				label: $_("msgItem.switchPersonaMenu"),
				icon: UserRound,
				value: curPersona ? (curPersona.alias?.trim() ? `${curPersona.name} (${curPersona.alias.trim()})` : curPersona.name) : speakerLabel,
				separator: true,
				children: personaChildren,
			});
		}
		if (plugins.on("translate")) out.push({ label: translation ? (showOriginal ? $_("msgItem.showTrans") : $_("msgItem.showOrig")) : $_("msgItem.translateMenu"), icon: Languages, disabled: toolBusy === "translate", onselect: translate });
		if (plugins.on("tts")) out.push(sayItem);
		if (plugins.on("imagegen") && isAi) out.push({ label: $_("msgItem.drawScene"), icon: ImagePlus, disabled: toolBusy === "draw", onselect: draw });
		out.push({ label: $_("common.delete"), icon: Trash2, danger: true, separator: true, onselect: remove });
		return out;
	});
	async function remove() {
		if (await confirmAction({ title: $_("msgItem.deleteTitle"), message: $_("msgItem.deleteMsg", { values: { no } }), confirmLabel: $_("common.delete"), danger: true })) await session.remove(msg);
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div bind:this={el} class="block sc-msg" class:ai={isAi} class:user={!isAi} class:sc-msg-ai={isAi} class:sc-msg-user={!isAi} class:sc-msg-hidden={meta.hidden} class:hidden={meta.hidden} class:selecting class:picked={selected} class:editing class:style-bubble={messageStyle === "bubble"} class:style-messenger={messageStyle === "messenger"} class:has-gutter={sideGutter} id="msg-{msg.id}" data-no={no} class:tapped onclick={tap} oncontextmenu={openMenu}>
	{#if sideGutter}
		<div class="msg-gutter">
			{#if selecting}<input class="pick" type="checkbox" checked={selected} aria-label={$_("msgItem.selectMsgAria", { values: { no } })} onclick={(e) => e.stopPropagation()} onchange={(e) => onselect?.(msg, e.currentTarget.checked)} />{/if}
			{#if avatar}
				<button
					type="button"
					class="avatar-btn"
					aria-label={$_("msgItem.viewAvatarAria", { values: { name: speakerLabel } })}
					onclick={(e) => {
						e.stopPropagation();
						imageViewer.open({ src: avatar, name: speakerLabel });
					}}
				>
					<Avatar name={speakerLabel} src={avatar} fit={avatarFit} shape={avatarShape === "none" ? "circle" : avatarShape} frameSrc={avatarFrameSrc} size={gutterAvatarSize} />
				</button>
			{:else}
				<Avatar name={speakerLabel} src={avatar} fit={avatarFit} shape={avatarShape === "none" ? "circle" : avatarShape} frameSrc={avatarFrameSrc} size={gutterAvatarSize} />
			{/if}
			<span class="no sc-msg-no">#{no}</span>
		</div>
	{/if}
	<div class="msg-main" class:msg-bubble-col={messageStyle === "bubble"} class:msg-body={messageStyle === "messenger"}>
	<div class="who sc-msg-head">
		{#if selecting && !sideGutter}<input class="pick" type="checkbox" checked={selected} aria-label={$_("msgItem.selectMsgAria", { values: { no } })} onclick={(e) => e.stopPropagation()} onchange={(e) => onselect?.(msg, e.currentTarget.checked)} />{/if}
		{#if showAvatar && !sideGutter}
			{#if avatar}
				<button
					type="button"
					class="avatar-btn"
					aria-label={$_("msgItem.viewAvatarAria", { values: { name: speakerLabel } })}
					onclick={(e) => {
						e.stopPropagation();
						imageViewer.open({ src: avatar, name: speakerLabel });
					}}
				>
					<Avatar name={speakerLabel} src={avatar} fit={avatarFit} shape={avatarShape === "none" ? "circle" : avatarShape} frameSrc={avatarFrameSrc} size={avatarShape === "rect" || avatarShape === "custom" ? 30 : 24} />
				</button>
			{:else}
				<Avatar name={speakerLabel} src={avatar} fit={avatarFit} shape={avatarShape === "none" ? "circle" : avatarShape} frameSrc={avatarFrameSrc} size={avatarShape === "rect" || avatarShape === "custom" ? 30 : 24} />
			{/if}
		{/if}
		<div class="who-meta">
			{#if !sideGutter}<span class="no sc-msg-no">#{no}</span>{/if}<b class="sc-msg-name">{speakerLabel}</b>
			{#if meta.hidden}<Badge><EyeOff /> {$_("msgItem.hiddenBadge")}</Badge>{/if}
			{#if (msg.meta as { ghost?: boolean } | null)?.ghost}<span class="ghost" role="img" aria-label={$_("msgItem.ghostLabel")} title={$_("msgItem.ghostLabel")}><PenLine size={12} /></span>{/if}
			{#if live}
				<span class="stamp">{$_("msgItem.creatingStamp")}</span>
			{:else if isAi && isLast && session.rewriting}
				<span class="stamp">{$_("msgItem.rewritingStamp")}</span>
			{:else}
				<span class="stamp">
					{#if theme.chat.showTimestamps}<time datetime={new Date(msg.createdAt).toISOString()} title={absolute(msg.createdAt)}>{relative(msg.createdAt)}</time>{/if}
					{#if isAi}<ProviderIcon {model} size={12} />{/if}
					{#if isAi && model && theme.chat.showModelName}<span class="model-name" title={model}>{model}</span>{/if}
					{#if theme.chat.showTokens && tokenCount > 0}<span class="token-count" title={tokenExact ? $_("msgItem.tokensExactTitle") : $_("msgItem.tokensEstTitle")}>{tokenExact ? "" : "~"}{tokenCount.toLocaleString()} tok</span>{/if}
					{#if meta.info?.cancelled}<span class="model">{$_("msgItem.stoppedStamp")}</span>{/if}
					{#if isAi && truncated}<button type="button" class="cut" title={$_("msgItem.cutTitle")} onclick={() => nav.go({ page: "settings", tab: "preset" })}>{$_("msgItem.cutLabel")}</button>{/if}
				</span>
			{/if}
		</div>
		{#if !editing && !live && !selecting}
			<div class="actions sc-msg-actions" role="toolbar" aria-label={$_("msgItem.actionsAria", { values: { no } })}>
				{#if readonly}
					{#if !layout.narrow}<IconButton label={$_("msgItem.branchReadMenu")} size="xs" onclick={() => onbranch(msg)}><GitBranch /></IconButton>{/if}
					<IconButton label={$_("msgItem.copyMenu")} size="xs" onclick={copy}><Copy /></IconButton>
					<IconButton label={folded ? $_("msgItem.expand") : $_("msgItem.collapseVisual")} size="xs" onclick={toggleFold}>
						{#if folded}<ChevronsUpDown />{:else}<ChevronsDownUp />{/if}
					</IconButton>
					{#if layout.narrow}
						<IconButton label={$_("msgItem.moreAria")} size="xs" onclick={(e) => { const r = e.currentTarget.getBoundingClientRect(); menuAt = { x: r.right, y: r.bottom + 4, align: "end" }; }}><Ellipsis /></IconButton>
					{:else if plugins.on("tts")}
						<IconButton label={speech.messageId === msg.id ? $_("msgItem.stopSpeak") : $_("msgItem.playAudio")} size="xs" disabled={speech.loading && speech.messageId === msg.id} onclick={say}>
							{#if speech.messageId === msg.id}<Square />{:else}<Volume2 />{/if}
						</IconButton>
					{/if}
				{:else}
				{#if !layout.narrow}<IconButton label={$_("msgItem.branchHere")} size="xs" onclick={() => onbranch(msg)}><GitBranch /></IconButton>{/if}
				<IconButton label={$_("msgItem.copyMenu")} size="xs" onclick={copy}><Copy /></IconButton>
				<IconButton label={$_("msgItem.editMenu")} size="xs" onclick={startEdit}><Pencil /></IconButton>
				<IconButton label={folded ? $_("msgItem.expand") : $_("msgItem.collapseVisual")} size="xs" onclick={toggleFold}>
					{#if folded}<ChevronsUpDown />{:else}<ChevronsDownUp />{/if}
				</IconButton>
				<!-- 좁은 화면: 나머지 동작은 메뉴로 (버튼이 많으면 화면 밖으로 나감) -->
				{#if layout.narrow}
					<IconButton label={$_("msgItem.moreAria")} size="xs" onclick={(e) => { const r = e.currentTarget.getBoundingClientRect(); menuAt = { x: r.right, y: r.bottom + 4, align: "end" }; }}><Ellipsis /></IconButton>
				{:else}
				<IconButton label={meta.chapter ? $_("msgItem.removeChapter") : $_("msgItem.startChapterTitle")} size="xs" onclick={chapter}>
					{#if meta.chapter}<BookmarkX />{:else}<Bookmark />{/if}
				</IconButton>
				<IconButton label={meta.hidden ? $_("msgItem.showToAi") : $_("msgItem.hideFromAi")} size="xs" onclick={() => session.setHidden(msg, !meta.hidden)}>
					{#if meta.hidden}<Eye />{:else}<EyeOff />{/if}
				</IconButton>
				{#if isAi && isLast}
					<IconButton label={$_("msgItem.regenFresh")} size="xs" disabled={session.busy} onclick={() => session.regenerate(false)}><RefreshCw /></IconButton>
					<IconButton label={$_("msgItem.regenWithTitle")} size="xs" disabled={session.busy} onclick={regenerateWith}><Sparkles /></IconButton>
				{/if}
				{#if isAi}
					<IconButton label={$_("msgItem.viewPrompt")} size="xs" onclick={() => onprompt(msg)}><FileSearch /></IconButton>
				{/if}
				{#if plugins.on("translate")}
					<IconButton label={translation ? (showOriginal ? $_("msgItem.showTrans") : $_("msgItem.showOrig")) : $_("msgItem.translateMenu")} size="xs" disabled={toolBusy === "translate"} onclick={translate}><Languages /></IconButton>
				{/if}
				{#if plugins.on("tts")}
					<IconButton label={voiceBusy ? $_("msgItem.makingVoice") : $_("msgItem.readAloud")} size="xs" disabled={voiceBusy} onclick={say}>
						<Volume2 />
					</IconButton>
				{/if}
				{#if plugins.on("imagegen") && isAi}
					<IconButton label={$_("msgItem.drawScene")} size="xs" disabled={toolBusy === "draw"} onclick={draw}><ImagePlus /></IconButton>
				{/if}
				<IconButton label={$_("common.delete")} size="xs" onclick={remove}><Trash2 /></IconButton>
				{/if}
				{/if}
			</div>
		{/if}
	</div>

	<div class:msg-card={messageStyle === "bubble"} class:msg-contents={messageStyle !== "bubble"}>
	{#if folded && !editing}
		<button class="folded-line" onclick={(e) => { e.stopPropagation(); open = true; }} title={$_("msgItem.expandTitle")}>{preview || $_("msgItem.emptyMsg")}</button>
	{:else if editing}
		<div class="edit">
			<Textarea bind:value={draft} autosize maxRows={20} aria-label={$_("msgItem.editAria")} />
			<div class="edit-btns">
				<Button size="sm" variant="ghost" onclick={() => (editing = false)}>{$_("common.cancel")}</Button>
				<Button size="sm" variant="primary" onclick={saveEdit}>{$_("common.save")}</Button>
			</div>
		</div>
	{:else}
		{#if meta.attachments?.length}
			<div class="attach">
				{#each meta.attachments as a (a)}<img src={fileSrc(a)} alt={$_("msgItem.attachedImgAlt")} loading="lazy" />{/each}
			</div>
		{/if}
		{#if !live && !readonly}<LintNote {msg} bind:showOriginal={lintOriginal} onupdate={(m) => session.update(m)} />{/if}
		{#if !live && !readonly}<PluginProcessNote {msg} bind:showOriginal={pluginOriginal} onupdate={(m) => session.update(m)} />{/if}
		{#if translation && !live}<p class="tr-note">{showOriginal ? $_("msgItem.origLabel") : $_("msgItem.transLabel", { values: { lang: translation.lang } })} · <button class="link" onclick={() => (showOriginal = !showOriginal)}>{showOriginal ? $_("msgItem.showTrans") : $_("msgItem.showOrig")}</button></p>{/if}
		{#if blocks.length}
			<!-- 상태창 고정은 AI 메시지만 (고정 자리도 AI 메시지에서 찾음, 5-F-4-2) -->
			<div class="msg-body sc-msg-body" class:tts-quotes={plugins.on("tts") && !live}>
				<RichText {blocks} {images} collapsePins={plugins.on("status") && msg.role === "assistant" ? (pinnedKeys ?? true) : false} />
			</div>
		{:else if live}
			<div class="typing"><TypingIndicator name={msg.name ?? ""} /></div>
		{/if}
		{#if varChanges.length && !live}
			<!-- AI가 바꾼 변수 (5-F-4-4): 이 응답(스와이프)이 바꾼 몫. 다시 만들면 되돌린다 -->
			<p class="var-changes sc-var-changes" title={$_("msgItem.varChangesTitle")}>
				{#each varChanges as c (c.key)}<span><b>{c.key}</b> {c.from ?? ""}→{c.to}</span>{/each}
			</p>
		{/if}
	{/if}
	{#if deliveries.length && !live && !editing}
		<p class="tr-note">
			{#each deliveries as d (d.messageId)}<button class="link" onclick={() => openDelivery(d.conversationId)}>📱 {$_("msgItem.smsSent", { values: { name: d.name } })}</button> {/each}
		</p>
	{/if}
	<!-- AI에게 숨긴 메시지: 접기·펼치기는 본문(한 줄 미리보기) 아래 -->
	{#if (meta.hidden || open === false) && !live && !editing}
		<button class="fold" aria-expanded={!folded} onclick={(e) => { e.stopPropagation(); toggleFold(); }}>
			<ChevronDown class={folded ? "rot" : ""} />{folded ? $_("msgItem.expand") : $_("msgItem.collapse")}
		</button>
	{/if}

	{#if drawn.length && !folded}
		<div class="drawn">
			{#each drawn as d (d.path)}
				<a href={fileSrc(d.path)} target="_blank" rel="noreferrer" title={d.prompt}><img src={fileSrc(d.path)} alt={d.prompt} loading="lazy" /></a>
			{/each}
		</div>
	{/if}
	{#if toolBusy === "draw"}<p class="tr-note">{$_("msgItem.drawingNote")}</p>{/if}

	<!-- 스와이프는 마지막 AI 메시지에서만: < 번호 > 한 세트 (끝에서 > 를 누르면 새 응답) -->
	{#if isAi && isLast && !editing && !live && !readonly}
		<div class="swipe">
			<IconButton label={$_("msgItem.prevSwipeAria")} size="sm" disabled={swipeId === 0 || session.busy} onclick={() => session.swipe(msg, -1)}><ChevronLeft /></IconButton>
			<span>{swipeId + 1} / {Math.max(swipes, 1)}</span>
			<IconButton label={swipeId >= swipes - 1 ? $_("msgItem.newSwipeAria") : $_("msgItem.nextSwipeAria")} size="sm" disabled={session.busy} onclick={() => session.swipe(msg, 1)}><ChevronRight /></IconButton>
		</div>
	{/if}
	</div>
	</div>
</div>
<ContextMenu at={markMenuAt} items={markMenuItems} footer={markColorItems} label={$_("msgItem.markMenuAria")} onclose={() => (markMenuAt = null)} />
{#if illustOpen}
	<ImageLibraryDialog open value={null} title={$_("msgItem.addIllustMenu")} onpick={addIllust} onupload={uploadIllust} onclose={() => (illustOpen = false)} />
{/if}
<ContextMenu at={menuAt} items={menuItems} label={$_("msgItem.msgMenuAria", { values: { no } })} sheet onclose={() => (menuAt = null)} />

<style>
	.var-changes {
		display: flex;
		flex-wrap: wrap;
		gap: 2px var(--space-3);
		margin: var(--space-1) 0 0;
		color: var(--text-muted);
		font-size: var(--text-xs);
	}
	.var-changes b {
		font-weight: 600;
	}
	.ghost {
		display: inline-flex;
		color: var(--text-faint);
	}
	.fold {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		margin: 2px 0 0 -6px;
		padding: 2px 6px;
		border: none;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-faint);
		font: inherit;
		font-size: var(--text-xs);
		cursor: pointer;
	}
	.fold:hover {
		background: var(--surface-2);
		color: var(--text-muted);
	}
	.fold :global(svg) {
		width: 12px;
		height: 12px;
		transition: transform var(--duration-fast) var(--ease);
	}
	.fold :global(.rot) {
		transform: rotate(-90deg);
	}
	.folded-line {
		display: block;
		width: 100%;
		padding: 0;
		border: none;
		background: none;
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		text-align: left;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.tr-note {
		margin: 0 0 4px;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.tr-note .link {
		padding: 0;
		border: none;
		background: none;
		color: var(--accent-text);
		font: inherit;
		cursor: pointer;
	}
	.drawn {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.drawn img {
		display: block;
		max-width: min(100%, 360px);
		border-radius: var(--radius-md);
	}
	.attach {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin: var(--space-1) 0 var(--space-2);
	}
	.attach img {
		display: block;
		max-width: 220px;
		max-height: 220px;
		border-radius: var(--radius-md);
		object-fit: cover;
		box-shadow: 0 0 0 1px var(--border);
	}
	.block {
		position: relative;
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		scroll-margin-top: var(--space-6);
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover {
			background: var(--surface-2);
		}
	}
	.block.selecting {
		cursor: pointer;
	}
	.block.picked {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.pick {
		width: 15px;
		height: 15px;
		accent-color: var(--accent);
	}
	.block :global(p) {
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.who {
		display: flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.who-meta {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px var(--space-2);
		min-width: 0;
	}
	.avatar-btn {
		display: inline-flex;
		padding: 0;
		border: none;
		background: none;
		cursor: zoom-in;
		flex: none;
		border-radius: var(--radius-xs);
	}
	.avatar-btn:focus-visible {
		outline: 2px solid var(--focus-ring);
		outline-offset: 2px;
	}
	.who b {
		white-space: nowrap;
	}
	.no {
		color: var(--text-faint);
		font-variant-numeric: tabular-nums;
	}
	.stamp {
		display: inline-flex;
		align-items: baseline;
		flex-wrap: wrap;
		gap: 4px 6px;
		color: var(--text-faint);
	}
	.stamp :global(svg) {
		align-self: center;
	}
	.model-name {
		max-width: 180px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-family: var(--font-mono, monospace);
		font-size: 11px;
		color: var(--text-faint);
	}
	.token-count {
		font-variant-numeric: tabular-nums;
		font-size: 11px;
		color: var(--text-faint);
		white-space: nowrap;
	}
	.stamp time {
		cursor: help;
	}
	/* 자리를 차지하지 않게 블록 오른쪽 위에 띄움 */
	.actions {
		position: absolute;
		top: 2px;
		right: var(--space-2);
		z-index: var(--z-float);
		display: flex;
		padding: 2px;
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
		opacity: 0;
		pointer-events: none;
		transition: opacity var(--duration-fast) var(--ease);
	}
	.block:focus-within .actions,
	.block.tapped .actions {
		opacity: 1;
		pointer-events: auto;
	}
	@media (hover: hover) and (pointer: fine) {
		.block:hover .actions {
			opacity: 1;
			pointer-events: auto;
		}
	}

	.hidden {
		opacity: 0.6;
		outline: 1px dashed var(--border-strong);
	}
	.swipe {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: 2px;
		margin-top: var(--space-2);
		font-size: var(--text-xs);
		color: var(--text-muted);
	}
	.edit {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin-top: var(--space-1);
	}
	/* 본문 감싸개: 배치에는 끼지 않음 (대사 눌러 듣기·테마 클래스용) */
	.msg-body {
		display: contents;
	}
	/* 만들어 둔 대사만 누를 수 있고, 호버하면 점선 밑줄로 표시 */
	.tts-quotes :global(q) {
		border-radius: var(--radius-sm);
	}
	.tts-quotes :global(q.voice-ready) {
		cursor: pointer;
		transition: background-color 0.15s, text-decoration-color 0.15s;
	}
	@media (hover: hover) {
		.tts-quotes :global(q.voice-ready:hover) {
			background: var(--surface-2);
			text-decoration: underline dotted var(--accent);
			text-underline-offset: 3px;
		}
	}
	.tts-quotes :global(q.speaking) {
		background: var(--surface-2);
		text-decoration: underline dotted var(--accent);
		text-underline-offset: 3px;
	}
	.typing {
		padding: var(--space-2) 0;
	}
	.edit-btns {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	.cut {
		padding: 0;
		border: none;
		background: none;
		color: var(--warning, var(--text-muted));
		font: inherit;
		cursor: pointer;
	}
	.cut:hover {
		text-decoration: underline;
	}

	/* ---- 공통 왼쪽 아바타 거터 (말풍선·메신저) ---- */
	.msg-main {
		min-width: 0;
	}
	.msg-contents {
		display: contents;
	}
	.msg-gutter {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		flex: none;
		padding-top: 2px;
	}
	.msg-gutter .no {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		padding: 1px 7px;
		border-radius: var(--radius-full, 999px);
		background: color-mix(in oklab, var(--text) 6%, transparent);
		color: var(--text-muted);
		font-size: 11px;
		line-height: 1.4;
		font-weight: 500;
	}

	/* ---- 메시지 스타일: 말풍선 (bubble — 왼쪽 아바타+#번호, 오른쪽 카드) ---- */
	.block.style-bubble {
		display: flex;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-bubble.user {
		border-left: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-bubble.hidden {
		outline: none;
	}
	.block.style-bubble.picked {
		outline: none;
	}
	.block.style-bubble .msg-bubble-col {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.block.style-bubble .msg-card {
		position: relative;
		width: 100%;
		min-width: 0;
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--border);
		border-radius: 4px var(--radius-lg) var(--radius-lg) var(--radius-lg);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
		transition: border-color var(--duration-fast) var(--ease), background var(--duration-fast) var(--ease);
	}
	.block.style-bubble.user .msg-card {
		border-color: color-mix(in oklab, var(--accent) 28%, var(--border));
		background: var(--accent-soft);
	}
	.block.style-bubble.hidden .msg-card {
		outline: 1px dashed var(--border-strong);
	}
	.block.style-bubble.picked .msg-card {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	.block.style-bubble .who b {
		font-size: var(--text-sm);
		color: var(--text);
	}
	.block.style-bubble .actions {
		top: 0;
		right: 0;
	}
	@media (hover: hover) and (pointer: fine) {
		.block.style-bubble:hover,
		.block.style-bubble.user:hover {
			background: transparent;
		}
		.block.style-bubble:hover .msg-card {
			border-color: var(--border-strong);
		}
		.block.style-bubble.user:hover .msg-card {
			background: var(--accent-soft-hover);
		}
	}

	/* ---- 메시지 스타일: 메신저 (p 태그 말풍선 + 모든 블록 동일 최대폭 + 사이드 아바타) ---- */
	.block.style-messenger {
		display: flex;
		flex-direction: row;
		align-items: flex-start;
		gap: var(--space-3);
		width: 100%;
		margin: 0;
		padding: var(--space-1) 0;
		border: none;
		border-radius: 0;
		background: transparent;
	}
	.block.style-messenger.user {
		flex-direction: row-reverse;
		border-left: none;
		background: transparent;
	}
	.block.style-messenger .msg-body {
		position: relative;
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
		align-items: flex-start;
	}
	.block.style-messenger.user .msg-body {
		align-items: flex-end;
	}
	.block.style-messenger .who {
		width: 100%;
	}
	.block.style-messenger.user .who {
		justify-content: flex-end;
	}
	.block.style-messenger .actions {
		top: 0;
		right: 0;
	}
	.block.style-messenger.user .actions {
		right: auto;
		left: 0;
	}
	.block.style-messenger .edit {
		width: 100%;
	}
	.block.style-messenger .swipe {
		width: 100%;
		justify-content: flex-start;
	}
	.block.style-messenger :global(.md) {
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: 100%;
	}
	.block.style-messenger.ai :global(.md) {
		align-items: flex-start;
	}
	.block.style-messenger.user :global(.md) {
		align-items: flex-end;
	}
	.block.style-messenger :global(.md > *),
	.block.style-messenger :global(.ui-html),
	.block.style-messenger :global(.html),
	.block.style-messenger :global(.illust),
	.block.style-messenger :global(.cg),
	.block.style-messenger .attach,
	.block.style-messenger .drawn,
	.block.style-messenger .folded-line {
		max-width: min(86%, 600px);
	}
	.block.style-messenger :global(.html) {
		width: 100%;
	}
	.block.style-messenger :global(.cg) {
		margin: 1em 0;
	}
	.block.style-messenger :global(.md > p) {
		display: inline-block;
		width: fit-content;
		max-width: min(86%, 600px);
		margin: 0;
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: 4px 16px 16px 16px;
		background: var(--surface-2);
	}
	.block.style-messenger :global(.md > p + p) {
		margin-top: 0;
		border-radius: 16px;
	}
	.block.style-messenger.user :global(.md > p) {
		max-width: min(86%, 600px);
		border-color: color-mix(in oklab, var(--accent) 28%, var(--border));
		border-radius: 16px 4px 16px 16px;
		background: var(--accent-soft);
	}
	.block.style-messenger.user :global(.md > p + p) {
		border-radius: 16px;
	}
	@media (hover: hover) and (pointer: fine) {
		.block.style-messenger:hover,
		.block.style-messenger.user:hover {
			background: transparent;
		}
	}

	/* 배경 이미지가 활성화된 대화 화면: article.text가 아닌 개별 메시지 버블·카드에 가림막을 적용 */
	:global(:root[data-bg-image]) .block.style-bubble,
	:global(:root[data-bg-image]) .block.style-bubble.user {
		background: transparent;
		backdrop-filter: none;
		-webkit-backdrop-filter: none;
		padding: 0;
		border-radius: 0;
	}
	:global(:root[data-bg-image]) .block.style-bubble .msg-card {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .block.style-bubble.user .msg-card {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
		backdrop-filter: blur(12px);
		-webkit-backdrop-filter: blur(12px);
	}
	:global(:root[data-bg-image]) .block.style-messenger,
	:global(:root[data-bg-image]) .block.style-messenger.user {
		background: transparent;
		backdrop-filter: none;
		-webkit-backdrop-filter: none;
		padding: var(--space-1) 0;
		border-radius: 0;
	}
	:global(:root[data-bg-image]) .block.style-messenger :global(.md > p) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .block.style-messenger.user :global(.md > p) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
	}
	:global(:root[data-bg-image]) .block:not(.style-messenger):not(.style-bubble) {
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) calc(var(--chat-bg-scrim-alpha, 0.35) * 100%),
			transparent
		);
		border-radius: var(--radius-lg);
		padding: var(--space-3) var(--space-4);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .user:not(.style-messenger):not(.style-bubble) {
		border: none;
		border-radius: var(--radius-lg);
		background: color-mix(
			in srgb,
			var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(95%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 15%)),
			transparent
		);
		backdrop-filter: blur(12px);
		-webkit-backdrop-filter: blur(12px);
		padding: var(--space-3) var(--space-4);
	}
	@media (hover: hover) and (pointer: fine) {
		:global(:root[data-bg-image]) .user:not(.style-messenger):not(.style-bubble):hover {
			background: color-mix(
				in srgb,
				var(--chat-bg-scrim-color, var(--bg-solid, var(--bg))) min(98%, calc(var(--chat-bg-scrim-alpha, 0.35) * 100% + 22%)),
				transparent
			);
			border-color: color-mix(in oklab, var(--text) 24%, transparent);
		}
	}
	:global(:root[data-theme="dark"][data-bg-image]) .ai {
		text-shadow: 0 1px 3px rgb(0 0 0 / 0.45);
	}
	:global(:root[data-theme="light"][data-bg-image]) .ai {
		text-shadow: 0 1px 2px rgb(255 255 255 / 0.65);
	}
	:global(:root[data-bg-image]) .who {
		color: color-mix(in oklab, var(--text) 82%, transparent);
	}
	:global(:root[data-bg-image]) .no,
	:global(:root[data-bg-image]) .stamp {
		color: color-mix(in oklab, var(--text) 72%, transparent);
	}
	:global(:root[data-bg-image]) .actions {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 80%, transparent);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
</style>
