<script lang="ts" module>
	/** 마지막으로 전용 값 알림을 띄운 캐릭터 (화면을 다시 열어도 같은 캐릭터면 다시 알리지 않음) */
	export const lastCharNotice: { id: string | null } = { id: null };
</script>

<script lang="ts">
	import { titlebarMenu } from "$app/titlebarMenu.svelte";
	import { _ } from "svelte-i18n";
	import { isSlash, runSlash, slashQueue } from "$features/slash/commands";
	import QuickReplyBar from "$features/slash/QuickReplyBar.svelte";
	import { quickReplies } from "$features/slash/quickReply.svelte";
	import { slashRuns } from "$features/slash/running.svelte";
	import { regexVersion } from "$shared/stores/regexVersion.svelte";
	import { onDestroy, tick, untrack } from "svelte";
	import { silentSend } from "$app/silentSend.svelte";
	import { Bookmark, ChevronRight, Gauge, Copy, CornerUpLeft, Eye, FastForward, GitBranch, ImagePlus, Images, IdCard, Languages, ListChecks, ListTree, Palette, PanelLeft, PenLine, Plus, RefreshCw, Send, SlidersHorizontal, Square, Trash2, Undo2, X, EllipsisVertical, BookOpen, Pen, Database, Scroll, Pencil, UserRound, Users, PinOff, Pin, FolderMinus, Download, Folder, Zap, Variable, Smartphone, ArrowRightLeft, CalendarClock } from "@lucide/svelte";
	import MoveConvDialog from "./MoveConvDialog.svelte";
	import { bookmarks, bookmarksOf, type ChatBookmark } from "./bookmarks";
	import { findTextRange, type MarkColor } from "./highlight";
	import { childrenOf, pathOf } from "./branches";
	import SidePanel from "$app/SidePanel.svelte";
	import { layout } from "$app/layout.svelte";
	import { currentStatusBlocks } from "$features/status/current";
	import { statusStart } from "$features/status/pin";
	import StatusStickers from "$features/status/StatusStickers.svelte";
	import { fade, fly } from "$shared/motion"; // 움직임 줄이기를 따름 (5-C-3-3)
	import { drops, extOf, isImage, storeFile } from "$app/drop.svelte";
	import { Button, type MenuItem } from "$shared/ui";
	import { confirmAction, promptText } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { Avatar, ContextMenu, Dialog, EmptyState, IconButton, Spinner, Textarea } from "$shared/ui";
	import Ghostwrite from "$features/ghost/Ghostwrite.svelte";
	import { ghost } from "$features/ghost/ghost.svelte";
	import { panel } from "$app/panel.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { theme } from "$app/theme.svelte";
	appSetting.load();
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import type { PromptMessage_Serialize } from "$ipc/bindings";
	import ChatPanel from "./ChatPanel.svelte";
	import ConvSidebar from "./ConvSidebar.svelte";
	import ParticleLayer from "$shared/particles/ParticleLayer.svelte";
	import TextCardDialog from "./TextCardDialog.svelte";
	import SentPromptDialog from "./SentPromptDialog.svelte";
	import SelectionMenu, { type CardInput } from "./SelectionMenu.svelte";
	import { registerComposer } from "$shared/html/bridge";
	import MessageItem from "./MessageItem.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { translateInput } from "$shared/stores/aiTools.svelte";
	import { toBlocks } from "./format";
	import RichText from "./RichText.svelte";
	import TypingIndicator from "./TypingIndicator.svelte";
	import { chatImport } from "./chatImport.svelte";
	import { cgVariants, pickVariants } from "./cgVariants";
	import { viewed } from "./viewed.svelte";
	import SceneSuggestion from "$features/phone/SceneSuggestion.svelte";
	import { chatPhone } from "$features/phone/chatPhone.svelte";
	import { library, type Conversation } from "./library.svelte";
	import { ChatSession, metaOf, type Message } from "./session.svelte";
	import { call, commands } from "$/shared/ipc/client";
	import { convActions } from "./actions";
	import { nav } from "$/app/nav.svelte";

	let { charId, convId, msgId, onopen }: { charId: string; convId: string; /** 열면 이 메시지로 (찾기 결과) */ msgId?: string; onopen: (id: string, msgId?: string) => void } = $props();

	const conv = $derived(library.conversation(convId));
	// "최근 본" 정렬용: 대화를 열 때마다 (이 기기에만)
	$effect(() => {
		const id = convId;
		untrack(() => viewed.mark(id));
	});
	const character = $derived(library.character(charId));
	// ---- 캐릭터 전용 값으로 바뀜 알림 (5-E-29-3, ADR-028 갱신): 전용 프리셋·페르소나가 있는 캐릭터에 들어갈 때만 ----
	// 자물쇠를 건 옵션은 그 대화의 값이라 알리지 않는다. 같은 캐릭터 안에서 대화를 옮길 때는 다시 알리지 않는다
	$effect(() => {
		const id = character?.id;
		if (!id) return;
		untrack(() => {
			if (id === lastCharNotice.id || !conv || conv.mode === "phone") return;
			lastCharNotice.id = id;
			const own: string[] = [];
			const preset = character?.defaultPromptPresetId;
			if (preset && !conv.promptPresetId && preset !== appSetting.value?.selectedPreset) own.push($_("chatView.ownPreset", { values: { name: library.presets.find((p) => p.id === preset)?.name ?? "?" } }));
			if (own.length) toasts.info($_("chatView.ownSwitchedToast", { values: { char: character?.name ?? "", items: own.join(" · ") } }));
		});
	});

	// 다른 대화의 메시지로 갈 때(분기·찾기 결과, 3-C-4-1): 정해 둔 시간 뒤가 아니라 그 대화를 다 읽은 뒤,
	// 맨 아래로 내리는 대신 그 메시지로 간다. 다 읽었는데 메시지가 없으면(지워졌거나 최근 2000개 밖) 맨 아래
	let pendingJump: { conv: string; msg: string } | null = null;

	// 대화가 바뀌면 새 세션
	let session = $state<ChatSession | null>(null);
	$effect(() => {
		const s = new ChatSession(convId);
		session = s;
		shownFrom = -1;
		void s.load().then(() => {
			if (session !== s) return;
			// 불러온 뒤에는 시작을 고정 (새 메시지가 와도 위쪽이 사라지지 않게)
			shownFrom = Math.max(0, s.messages.length - PAGE);
			const p = pendingJump;
			pendingJump = null;
			if (p && p.conv === s.convId && s.messages.some((m) => m.id === p.msg)) {
				stick = false;
				void tick().then(() => jumpTo(p.msg));
			} else void scrollToEnd(true);
		});
	});

	// 폰에서 "만나서 이어가기"를 확정했으면 이 대화방이 다 읽힌 뒤 한 번 응답을 만든다 (M127)
	$effect(() => {
		const req = chatPhone.meetRequest;
		const s = session;
		if (!req || !s || s.convId !== req.hostId || s.loading || s.busy) return;
		chatPhone.meetRequest = null;
		untrack(() => void s.meet(req.phoneId).then(() => scrollToEnd(true)));
	});

	// ---- 긴 대화: 최근 PAGE개만 그리고, 위로 올리면 더 그린다 (1-D-5) ----
	// 메시지 2000개를 한 번에 그리면 화면이 수십 초 멈췄다. 데이터(session.messages)는 전부 두고 그리는 것만 나눈다
	const PAGE = 80;
	/** 그리기 시작하는 메시지 번호. -1 = 아직 정하지 않음(최근 PAGE개) — 불러오자마자 전부 그리는 일이 없게 */
	let shownFrom = $state(-1);
	const start = $derived.by(() => {
		const len = session?.messages.length ?? 0;
		return shownFrom < 0 ? Math.max(0, len - PAGE) : Math.min(shownFrom, len);
	});
	const visible = $derived(session ? session.messages.slice(start) : []);
	/** 위쪽에 PAGE개 더 (읽던 자리는 그대로) */
	async function showEarlier(target = Math.max(0, start - PAGE)) {
		if (!scroller || start === 0) return;
		const before = scroller.scrollHeight - scroller.scrollTop;
		shownFrom = Math.max(0, target);
		await tick();
		if (scroller) scroller.scrollTop = scroller.scrollHeight - before;
	}
	$effect(() => {
		if (!library.images[charId]) void library.loadImages(charId);
	});

	// 화면용 글 (표시용 정규식·{{char}}/{{user}} 이름). 메시지가 바뀔 때마다
	$effect(() => {
		const s = session;
		if (!s || s.loading) return;
		// 정규식은 대화 → 캐릭터 기본 → 앱 설정 프리셋에 딸리기도 해서, 셋 중 무엇이 바뀌어도 다시 만든다
		const key = `${conv?.personaId}:${conv?.promptPresetId}:${character?.defaultPromptPresetId}:${appSetting.value?.selectedPreset}:${regexVersion.n}`;
		// 상태창은 화면 밖의 이전 메시지에서도 찾는다. 나머지는 그릴 범위만 변환.
		if (!s.busy) void s.refreshDisplay(key, statusBlockOn && selectedPinKeys.size ? Math.min(start, statusStart(s.messages)) : start);
	});

	// 오른쪽 패널 탭은 타이틀바에 그려진다
	$effect(() =>
		panel.register([
			{ id: "settings", label: $_("chatView.tabSettings"), icon: SlidersHorizontal },
			{ id: "context", label: $_("chatView.tabContext"), icon: Gauge },
			{ id: "toc", label: $_("chatView.tabToc"), icon: ListTree },
			...(plugins.on("memory") ? [{ id: "memory", label: $_("chatView.tabMemory"), icon: Database }] : []),
			{ id: "branches", label: $_("chatView.tabBranches"), icon: GitBranch },
			{ id: "assets", label: $_("chatView.tabAssets"), icon: Images },
			// 다인봇 출연진 (M46)
			{ id: "cast", label: $_("chatView.tabCast"), icon: Users },
			...(plugins.on("slash") ? [{ id: "quickreply", label: $_("chatView.tabQuickReply"), icon: Zap }] : []),
			...(plugins.on("status") ? [{ id: "status", label: $_("chatView.tabStatus"), icon: Variable }] : []),
			// 일과 (5-O-6-1, ADR-041 ⑥): 스케줄 기능이 켜졌을 때 그 대화 캐릭터의 일과
			...(plugins.on("schedule") ? [{ id: "schedule", label: $_("chatView.tabSchedule"), icon: CalendarClock }] : []),
			{ id: "theme", label: $_("chatView.tabTheme"), icon: Palette },
			// 대화방 폰: 이 대화방의 페르소나가 들고 있는 폰 (폰 기능이 켜졌을 때)
			...(plugins.on("phone") && conv?.mode !== "phone" ? [{ id: "phone", label: $_("chatView.tabPhone"), icon: Smartphone }] : []),
		]),
	);

	const LIST_KEY = "sc.chat.list";
	let showList = $state((() => {
		try {
			return localStorage.getItem(LIST_KEY) !== "0";
		} catch {
			return true;
		}
	})());
	// 휴대폰: 목록은 겹쳐 여는 서랍, 기본 닫힘 (기억하지 않음)
	let mobileList = $state(false);
	const listShown = $derived(layout.narrow ? mobileList : showList);
	// 대화 목록 열기·닫기는 제목 표시줄 ⋯ 메뉴에 (입력창 + 메뉴에서 옮김, M97-11)
	$effect(() => titlebarMenu.register(() => [{ label: listShown ? $_("chatView.closeListAria") : $_("chatView.openListAria"), icon: PanelLeft, onselect: toggleList }]));
	function toggleList() {
		if (layout.narrow) return void (mobileList = !mobileList);
		showList = !showList;
		try {
			localStorage.setItem(LIST_KEY, showList ? "1" : "0");
		} catch {
			/* 무시 */
		}
	}

	/** <cg>키</cg> → 이미지 주소 (켜진 것만이 아니라 전부: 예전 응답도 그대로 보이게) */
	/** 받는 중인 새 응답 (끝의 <image> 그림 프롬프트는 저장할 때 빠지므로 숨김) */
	// ---- 상태창 (5-F-4-2): 가장 최근 메시지의 상태창 하나 ----
	const statusBlockOn = $derived(!!session && plugins.on("status"));
	// 상태창 정규식 필터 (5-F-5-1): statusWindow=true 로 설정된 정규식 출처만 보임
	let _statusScripts = $state<import("$ipc/bindings").RegexScript_Serialize[]>([]);
	$effect(() => {
		void regexVersion.n;
		if (!conv) return;
		void call(commands.listRegexScripts(), { source: "regex", silent: true })
			.then((r) => (_statusScripts = r))
			.catch(() => (_statusScripts = []));
	});
	/** 정규식 출처 → 이름 (스티커 이름) */
	const statusNames = $derived(Object.fromEntries(_statusScripts.map((s) => [`status:${s.id}`, s.name])));
	const _isStatusRegex = (s: import("$ipc/bindings").RegexScript_Serialize) =>
		!!(s.extraJson as { statusWindow?: boolean } | null)?.statusWindow;
	const activePresetId = $derived(conv?.promptPresetId || character?.defaultPromptPresetId || appSetting.value?.selectedPreset || null);
	const selectedPinKeys = $derived(
		new Set(
			_statusScripts
				.filter(
					(s) =>
						s.enabled &&
						s.target === "display" &&
						(s.scope === "global" ||
							(s.scope === "character" && s.scopeId === conv?.characterId) ||
							(s.scope === "preset" && !!activePresetId && s.scopeId === activePresetId)),
				)
				.filter(_isStatusRegex)
				.map((s) => `status:${s.id}`),
		),
	);
	const statusBlocks = $derived(statusBlockOn && session ? currentStatusBlocks(conv, session.messages, session.display, plugins.on("html"), undefined, selectedPinKeys) : []);
	// 상태창 틀·변수 정의는 이 캐릭터로 들어올 때 한 번 읽는다 (플러그인이 켜졌을 때만)
	$effect(() => {
		const id = character?.id;
		if (!id || !plugins.on("status")) return;
		untrack(() => {
			void library.loadStatusTemplate(id);
			void library.loadVarDefs(id);
		});
	});
	const liveBlocks = $derived(session?.live?.kind === "send" ? toBlocks(session.live.text.replace(/<image>[\s\S]*?(<\/image>|$)/i, ""), { safeHtml: plugins.on("html") }) : []);
	/** 메시지 프로필 그림 (5-E-9): 테마 설정에서 켰을 때만. AI는 그 캐릭터, 내 글은 보낸 페르소나(없으면 대화의 페르소나) */
	const showAvatars = $derived(theme.chat.showAvatars);
	/** 메시지를 쓴 캐릭터·페르소나 (그림·확대 위치용) — 과거 메시지는 보낸 시점의 페르소나를 유지 */
	function ownerOf(m: Message) {
		if (m.role === "assistant") return library.character(m.characterId ?? charId);
		if (m.role !== "user") return undefined;
		const sender = (m.meta as { sender?: { id?: string; name?: string } } | null)?.sender;
		if (sender?.id) return library.persona(sender.id);
		const name = (m.name ?? sender?.name ?? "").trim();
		if (name) {
			const cur = library.persona(library.convPersonaId(conv));
			if (cur && cur.name.trim() === name) return cur;
			return library.personas.find((p) => p.name.trim() === name);
		}
		return library.persona(library.convPersonaId(conv));
	}
	function avatarOf(m: Message): string | null | undefined {
		if (!showAvatars) return undefined;
		const path = ownerOf(m)?.avatar;
		return path ? fileSrc(path) : null;
	}
	// 키 → 그림들. 선택된 에셋 버전을 우선 쓰고, 없는 키워드는 기본("") 폴더 에셋으로 폴백한다
	const imageVariants = $derived(
		cgVariants(
			(library.images[charId] ?? []).map((i) => ({ key: i.key, src: imageSrc(i) ?? null, folder: i.folder })),
			!!appSetting.value?.cgGroupVariants,
			library.assetVersion[charId] ?? null,
		),
	);
	const images = $derived(pickVariants(imageVariants, "live"));

	// 챕터 번호
	const chapters = $derived.by(() => {
		const out: Record<string, number> = {};
		let n = 0;
		for (const m of session?.messages ?? []) if (metaOf(m).chapter) out[m.id] = ++n;
		return out;
	});

	// ---- 스크롤: 맨 아래 근처면 새 내용에 따라감 + 모바일 스크롤 방향에 따라 주변 UI 숨김 ----
	let scroller: HTMLDivElement | undefined = $state();
	let stick = true;
	let lastScrollTop = 0;
	let scrollDelta = 0;
	function onscroll() {
		if (!scroller) return;
		const st = scroller.scrollTop;
		const nearBottom = scroller.scrollHeight - st - scroller.clientHeight < 80;
		stick = nearBottom;
		if (st < 300 && start > 0) void showEarlier();
		if (layout.narrow) {
			const diff = st - lastScrollTop;
			if (st <= 24 || nearBottom) {
				layout.chromeHidden = false;
				scrollDelta = 0;
			} else if ((diff > 0 && scrollDelta < 0) || (diff < 0 && scrollDelta > 0)) {
				scrollDelta = diff;
			} else {
				scrollDelta += diff;
				if (scrollDelta > 28) {
					layout.chromeHidden = true;
					scrollDelta = 0;
				} else if (scrollDelta < -18) {
					layout.chromeHidden = false;
					scrollDelta = 0;
				}
			}
		}
		lastScrollTop = st;
	}
	async function scrollToEnd(force = false) {
		await tick();
		if (scroller && (force || stick)) scroller.scrollTop = scroller.scrollHeight;
	}
	$effect(() => {
		void session?.messages.length;
		void session?.live?.text;
		void scrollToEnd();
	});
	export async function jumpTo(id: string, mark?: ChatBookmark) {
		// 아직 그리지 않은 앞쪽 메시지면 거기까지 먼저 그린다
		const at = session?.messages.findIndex((m) => m.id === id) ?? -1;
		if (at >= 0 && at < start) {
			shownFrom = Math.max(0, at - 5);
			await tick();
		}
		const block = document.getElementById(`msg-${id}`);
		// 북마크면 그 글이 있는 자리로 (접혔거나 다른 스와이프라 못 찾으면 메시지 처음으로)
		const hit = block && mark ? findTextRange(block, mark.text) : null;
		const target = hit ? (hit.startContainer.parentElement ?? block) : block;
		target?.scrollIntoView({ behavior: "smooth", block: hit ? "center" : "start" });
	}
	/** 패널에서 이동: 폰에서는 패널이 화면을 덮으므로 닫고 그 자리를 바로 보여줌 */
	function jumpFromPanel(id: string, mark?: ChatBookmark) {
		if (layout.narrow && panel.open) panel.toggle();
		return jumpTo(id, mark);
	}
	/** 메시지별 북마크 (본문에 형광펜으로 칠함) */
	const marksByMsg = $derived.by(() => {
		const map = new Map<string, ChatBookmark[]>();
		for (const b of bookmarksOf(conv)) map.set(b.messageId, [...(map.get(b.messageId) ?? []), b]);
		return map;
	});

	// ---- 입력 ----
	let draft = $state("");
	/** 다음 메시지에 붙일 이미지 (보낼 때 디스크에 저장) */
	let pending = $state<{ file: File; url: string }[]>([]);
	onDestroy(() => {
		for (const p of pending) URL.revokeObjectURL(p.url);
	});
	const MAX_ATTACH = 6;
	function attach(files: File[]) {
		const imgs = files.filter(isImage).slice(0, Math.max(0, MAX_ATTACH - pending.length));
		if (imgs.length < files.filter(isImage).length) toasts.info($_("chatView.maxAttachToast", { values: { max: MAX_ATTACH } }));
		pending = [...pending, ...imgs.map((file) => ({ file, url: URL.createObjectURL(file) }))];
	}
	function unattach(i: number) {
		URL.revokeObjectURL(pending[i].url);
		pending = pending.filter((_, j) => j !== i);
	}
	function onpaste(e: ClipboardEvent) {
		const files = Array.from(e.clipboardData?.files ?? []).filter(isImage);
		if (!files.length) return;
		e.preventDefault();
		attach(files);
	}
	let sending = $state(false);
	let fileInput: HTMLInputElement | undefined = $state();
	async function send() {
		const target = session;
		if (!target || target.busy || sending || slashRuns.isRunning(target.convId)) return;
		// 빈 입력도 보낼 수 있다: 사용자 메시지 없이 AI가 새 메시지로 답함 (이어 쓰기는 + 메뉴의 "이어서 응답 받기", 5-E-26)
		const text = draft;
		const items = pending;
		// 슬래시 커맨드 (코어 플러그인 slash, 5-E-20-5): 메시지로 보내지 않고 스크립트로 실행
		if (plugins.on("slash") && !items.length && isSlash(text)) {
			draft = "";
			stick = true;
			await runSlash(text, target, {
				input: "",
				setInput: (v) => {
					if (session === target) draft = v;
				},
			});
			return;
		}
		sending = true;
		let paths: string[];
		try {
			paths = await Promise.all(items.map((p) => storeFile(p.file, true)));
		} catch {
			sending = false;
			return; // 토스트는 call이 띄움. 입력과 첨부는 그대로 둠
		}
		sending = false;
		// 첨부를 저장하는 사이 다른 방으로 이동하거나 내용을 고쳤으면 새 입력을 지우거나 보내지 않는다.
		if (session !== target || draft !== text || pending !== items || target.busy) return;
		draft = "";
		pending = [];
		stick = true;
		try {
			await target.send(text, paths, items.map((p) => p.url), ghost.takeUsed(target.convId));
		} finally {
			for (const p of items) URL.revokeObjectURL(p.url);
		}
	}

	/** 몰래 보내기 (5-L-3): 응답 없이 내 말로 저장만. 다음 응답 때 기록에 들어감 (요금 없음) */
	async function sendSilent() {
		const target = session;
		if (!target || target.busy || sending || slashRuns.isRunning(target.convId)) return;
		const text = draft.trim();
		const items = pending;
		if (!text && !items.length) return;
		const conv = library.conversation(convId);
		if (!conv) return;
		sending = true;
		let paths: string[];
		try {
			paths = await Promise.all(items.map((p) => storeFile(p.file, true)));
		} catch {
			sending = false;
			return;
		}
		if (session !== target || draft.trim() !== text || pending !== items || target.busy) {
			sending = false;
			return;
		}
		const persona = library.persona(library.convPersonaId(conv));
		try {
			const saved = await call(
				commands.appendMessage({
					conversationId: target.convId,
					seq: (target.last?.seq ?? 0) + 1,
					role: "user",
					name: persona?.name ?? null,
					content: text,
					characterId: null,
					meta: {
						sender: { type: "user", name: persona?.name ?? null, id: persona?.id ?? null, kind: "persona" },
						silent: true,
						...(paths.length ? { attachments: paths } : {}),
					},
				}),
				{ source: "chat" },
			);
			if (session === target) {
				if (draft.trim() === text) draft = "";
				stick = true;
				target.messages = [...target.messages, saved];
			}
			pending = pending.filter((p) => !items.includes(p));
			for (const p of items) URL.revokeObjectURL(p.url);
			await library.refresh(target.convId);
			toasts.success($_("chatView.silentSaved"));
		} finally {
			sending = false;
		}
	}
	const sendSilentRef = () => void sendSilent();
	const unregisterSilent = silentSend.register(sendSilentRef);
	onDestroy(unregisterSilent);

	let readerEl: HTMLElement | undefined = $state();
	// 파일을 끌어다 놓으면: 이미지는 첨부, .jsonl은 이 캐릭터의 대화로 가져오기
	$effect(() =>
		drops.register({
			priority: 1,
			// 읽는 영역에 놓은 것만 (오른쪽 패널은 에셋·프리셋이 받음)
			zone: () => readerEl,
			label: $_("chatView.dropLabel"),
			hint: $_("chatView.dropHint"),
			accept: (f) => isImage(f) || extOf(f) === "jsonl",
			ondrop: async (files) => {
				attach(files.filter(isImage));
				await chatImport.run(files.filter((x) => extOf(x) === "jsonl"), charId, onopen);
			},
		}),
	);
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
		// 설정: Enter로 보내기. 끄면 Ctrl+Enter
		if (appSetting.sendOnEnter || e.ctrlKey || e.metaKey) {
			e.preventDefault();
			void send();
		}
	}
	let plusMenu = $state<{ x: number; y: number; above: boolean } | null>(null);
	let qrShowAll = $state(false);
	let ghostRef = $state<ReturnType<typeof Ghostwrite> | undefined>();
	const messageStyle = $derived(theme.chat.messageStyle ?? "document");
	function openPlus(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		// 메뉴 실제 높이로 버튼 바로 위에 (항목 수가 달라도, 모바일에서 잘리지 않게 — M64)
		plusMenu = { x: r.left, y: r.top - 8, above: true };
	}

	// ---- HTML 블록의 선택지 → 입력칸 / 보내기 / 슬래시(triggerSlash) ----
	const queueSlash = slashQueue();
	$effect(() =>
		registerComposer(({ action, text }) => {
			if (action === "slash") {
				if (session) queueSlash(text, session, () => ({ input: draft, setInput: (v) => (draft = v) }));
				return;
			}
			if (action === "send" && session && !session.busy) {
				draft = text;
				void send();
			} else {
				draft = text;
			}
		}),
	);

	// ---- 글 고르기 메뉴는 SelectionMenu (읽기 화면과 같이 씀). 이미지 카드는 여기서 띄운다 ----
	let card = $state<CardInput | null>(null);
	/** 북마크 탭에서: 북마크한 글을 이미지 카드로 */
	function cardFromMark(b: ChatBookmark) {
		const msg = session?.messages.find((x) => x.id === b.messageId);
		card = { text: b.text, speaker: msg?.name ?? (msg?.role === "assistant" ? character?.name : undefined), time: msg?.createdAt };
	}

	// ---- 북마크 삭제 (본문의 형광펜을 눌러서) ----
	async function colorMark(b: ChatBookmark, color: MarkColor) {
		if (conv) await bookmarks.setColor(conv, b.id, color);
	}
	async function removeMark(b: ChatBookmark) {
		if (conv) await bookmarks.remove(conv, b.id);
	}

	// ---- 챕터 이름 바꾸기 (오른쪽 클릭 / 꾹 누르기) ----
	async function renameChapter(m: Message) {
		const cur = metaOf(m).chapter ?? "";
		const t = await promptText({ title: $_("chatView.renameChapterTitle"), message: $_("chatView.renameChapterMsg"), input: { value: cur, placeholder: $_("chatView.chapterPlaceholder") }, confirmLabel: $_("chatView.renameConfirm") });
		if (t === null || t === undefined) return;
		await session?.setChapter(m, t.trim() || null);
	}
	let pressTimer: ReturnType<typeof setTimeout> | undefined;
	function pressStart(e: PointerEvent, m: Message) {
		if (e.pointerType === "mouse") return;
		clearTimeout(pressTimer);
		pressTimer = setTimeout(() => void renameChapter(m), 550);
	}
	function pressEnd() {
		clearTimeout(pressTimer);
	}

	// ---- 분기: 부모 대화 ----
	const branchInfo = $derived((conv?.meta as { branch?: { parentId: string; messageId: string; seq: number } } | null)?.branch ?? null);
	const parentConv = $derived(branchInfo ? library.conversation(branchInfo.parentId) : undefined);
	function goParent() {
		if (!parentConv || !branchInfo) return;
		openAt(parentConv.id, branchInfo.messageId);
	}
	/** 다른 대화를 열고, 주면 그 메시지로 스크롤 (갈라진 지점) */
	function openAt(id: string, messageId?: string) {
		if (id === convId) return messageId && jumpTo(messageId);
		onopen(id);
		if (messageId) pendingJump = { conv: id, msg: messageId };
	}
	// 주소로 받은 메시지 (설정 > 메모리의 찾기 결과 등): 이미 읽은 대화면 바로, 아니면 다 읽은 뒤에
	$effect(() => {
		if (!msgId) return;
		const s = untrack(() => session);
		if (s && s.convId === convId && !s.loading) void jumpTo(msgId);
		else pendingJump = { conv: convId, msg: msgId };
	});
	// 분기 경로: 맨 위 조상 › … › 지금. 갈래가 있으면 그 수도
	const path = $derived(conv ? pathOf(conv) : []);
	const kids = $derived(conv ? childrenOf(conv.id).length : 0);

	// ---- 여러 메시지 고르기 / 삭제 ----
	let selecting = $state(false);
	let picked = $state<Set<string>>(new Set());
	function startSelect() {
		picked = new Set();
		selecting = true;
	}
	function pick(m: Message, on: boolean) {
		const next = new Set(picked);
		if (on) next.add(m.id);
		else next.delete(m.id);
		picked = next;
	}
	function pickAll() {
		picked = picked.size === (session?.messages.length ?? 0) ? new Set() : new Set(session?.messages.map((m) => m.id));
	}
	async function removePicked() {
		if (!session || !picked.size) return;
		if (!(await confirmAction({ title: $_("chatView.deleteMsgsTitle"), message: $_("chatView.deleteMsgsMsg", { values: { count: picked.size } }), confirmLabel: $_("chatView.deleteCountBtn", { values: { count: picked.size } }), danger: true }))) return;
		const n = await session.removeMany([...picked]);
		toasts.success($_("chatView.deletedCountToast", { values: { count: n } }));
		selecting = false;
		picked = new Set();
	}
	function cancelPicked() {
		selecting = false;
		picked = new Set();
	}
	$effect(() => {
		void convId;
		selecting = false;
		qrShowAll = false;
	});

	// ---- 분기 / 보낸 컨텍스트 ----
	async function branch(m: Message) {
		const c = await library.branch(convId, m.id).catch(() => null);
		if (c) onopen(c.id);
	}
	let prompt = $state<{ msg: Message; data: PromptMessage_Serialize | null } | null>(null);
	async function showPrompt(m: Message) {
		const data = await session?.sentPrompt(m).catch(() => null);
		prompt = { msg: m, data: data ?? null };
	}
	const roleName = $derived({ system: $_("chatExtra.roles.system"), user: $_("chatExtra.roles.user"), assistant: $_("chatExtra.roles.assistant") });
	const sourceName = $derived<Record<string, string>>({
		preset: $_("chatExtra.sources.preset"),
		world_info: $_("chatExtra.sources.world_info"),
		system_rules: $_("chatExtra.sources.system_rules"),
		chat_images: $_("chatExtra.sources.chat_images"),
		dynamic_rules: $_("chatExtra.sources.dynamic_rules"),
		character: $_("chatExtra.sources.character"),
		persona: $_("chatExtra.sources.persona"),
		examples: $_("chatExtra.sources.examples"),
		chat: $_("chatExtra.sources.chat"),
		user_input: $_("chatExtra.sources.user_input"),
		qr: $_("chatExtra.sources.qr"),
		author_note: $_("chatExtra.sources.author_note"),
		inject: "/inject",
		recall: $_("chatExtra.sources.recall"),
		summary: $_("chatExtra.sources.summary"),
		memory_graph: $_("chatExtra.sources.memory_graph"),
		memory_profile: $_("chatExtra.sources.memory_profile"),
		regen_extra: $_("chatExtra.sources.regen_extra"),
		plugin: $_("chatExtra.sources.plugin"),
		ghost: $_("chatExtra.sources.ghost"),
	});

	/** 다른 캐릭터로 옮기는 중인 대화 (5-O-3) */
	let moving = $state<Conversation | null>(null);
</script>

<div class="chat sc-chat" class:no-list={!listShown || layout.narrow} class:no-panel={!panel.open || layout.narrow}>
	{#if listShown && layout.narrow}
		<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (목록 버튼으로도 닫힘) -->
		<div class="list-scrim" transition:fade={{ duration: 150 }} onclick={() => (mobileList = false)}></div>
		<div class="list-drawer" transition:fly={{ x: -320, duration: 200 }}>
			<ConvSidebar {charId} {convId} onopen={(id, m) => { mobileList = false; onopen(id, m); }} oncreate={async () => { mobileList = false; onopen((await library.createConversation(charId)).id); }} onclose={toggleList} />
		</div>
	{:else if listShown}
		<ConvSidebar {charId} {convId} {onopen} oncreate={async () => onopen((await library.createConversation(charId)).id)} onclose={toggleList} />
	{/if}

	<section class="reader" bind:this={readerEl}>
		{#if plugins.on("particles")}<ParticleLayer characterId={conv?.characterId} />{/if}
		{#if selecting}
			<div class="selbar" role="toolbar" aria-label={$_("chatView.selectToolbarAria")}>
				<b>{$_("chatView.selectedCount", { values: { count: picked.size } })}</b>
				<Button size="sm" variant="ghost" onclick={pickAll}>{picked.size === (session?.messages.length ?? 0) && picked.size ? $_("chatView.deselectAll") : $_("chatView.selectAll")}</Button>
				<span class="sp"></span>
				<Button size="sm" variant="danger" disabled={!picked.size} onclick={removePicked}>{#snippet icon()}<Trash2 />{/snippet}{$_("common.delete")}</Button>
				<IconButton label={$_("chatView.endSelectAria")} size="sm" onclick={cancelPicked}><X /></IconButton>
			</div>
		{/if}

		<!-- 상태창 스티커 (사용자 요청): 데스크톱·좁은 화면 모두 끌어 옮기는 스티커, 누르면 펼침 -->
		{#if statusBlockOn && conv}
			<StatusStickers selected={selectedPinKeys} blocks={statusBlocks} ownerId={conv.characterId} names={statusNames} />
		{/if}
		<!-- svelte-ignore a11y_no_static_element_interactions (글 고르기 끝 감지) -->
		<div class="scroll sc-chat-scroll" bind:this={scroller} {onscroll}>
			{#if !session || session.loading}
				<div class="center"><Spinner /></div>
			{:else if !conv}
				<EmptyState title={$_("chatView.notFoundTitle")} description={$_("chatView.notFoundDesc")} />
			{:else}
				<article class="text sc-chat-log">
					{#if !session.messages.length && !session.live}
						<p class="empty">{$_("chatView.emptyChatHint")}</p>
					{/if}
					{#if start > 0}
						<button class="earlier" onclick={() => showEarlier()}>{$_("chatView.showEarlier", { values: { count: Math.min(PAGE, start) } })} <small>{$_("chatView.earlierRemaining", { values: { count: start } })}</small></button>
					{/if}
					{#each visible as m, j (m.id)}
						{@const i = start + j}
						{@const ch = metaOf(m).chapter}
						{#if ch}
							<!-- svelte-ignore a11y_no_noninteractive_element_interactions (오른쪽 클릭·꾹 누르기로 이름 바꾸기, 키보드는 메시지 동작의 챕터 버튼) -->
							<h2 class="chapter sc-chapter" id="chapter-{m.id}" title={$_("chatView.chapterTitle")} oncontextmenu={(e) => { e.preventDefault(); void renameChapter(m); }} onpointerdown={(e) => pressStart(e, m)} onpointerup={pressEnd} onpointerleave={pressEnd}><span>{$_("chatView.chapterNum", { values: { num: chapters[m.id] } })}</span>{ch}</h2>
						{/if}
						<MessageItem msg={m} no={i + 1} avatar={avatarOf(m)} avatarFit={ownerOf(m)?.avatarFit} {session} images={pickVariants(imageVariants, m.id)} isLast={i === session.messages.length - 1} onbranch={branch} onprompt={showPrompt} {selecting} selected={picked.has(m.id)} onselect={pick} marks={marksByMsg.get(m.id)} oncard={cardFromMark} onmarkremove={removeMark} onmarkcolor={colorMark} pinnedKeys={selectedPinKeys} />
					{/each}

					{#if session.live?.kind === "send"}
						{@const livePersona = library.persona(library.convPersonaId(conv))}
						{@const liveUserShape = theme.chat.userAvatarFrame}
						{@const liveCharShape = theme.chat.charAvatarFrame}
						{@const liveUserGutter = (messageStyle === "bubble" || messageStyle === "messenger") && showAvatars && liveUserShape !== "none"}
						{@const liveCharGutter = (messageStyle === "bubble" || messageStyle === "messenger") && showAvatars && liveCharShape !== "none"}
						{@const liveGutterSize = layout.narrow ? 36 : 42}
						{#if session.live.userText || session.live.userImages}
							<div class="block user pending sc-msg sc-msg-user sc-msg-live" class:style-bubble={messageStyle === "bubble"} class:style-messenger={messageStyle === "messenger"}>
								{#if liveUserGutter}
									<div class="msg-gutter">
										<Avatar name={livePersona?.name ?? $_("chatView.meFallback")} src={fileSrc(livePersona?.avatar)} fit={livePersona?.avatarFit} shape={liveUserShape} frameSrc={liveUserShape === "custom" ? fileSrc(theme.chat.userAvatarFrameImage) : null} size={liveGutterSize} />
										<span class="no sc-msg-no">#{session.messages.length + 1}</span>
									</div>
								{/if}
								<div class="msg-main" class:msg-bubble-col={messageStyle === "bubble"} class:msg-body={messageStyle === "messenger"}>
									<div class="who sc-msg-head">{#if !liveUserGutter}<span class="no sc-msg-no">#{session.messages.length + 1}</span>{/if}<b class="sc-msg-name">{livePersona?.name ?? $_("chatView.meFallback")}</b><span class="stamp">{$_("chatView.sendingStamp")}</span></div>
									<div class:msg-card={messageStyle === "bubble"} class:msg-contents={messageStyle !== "bubble"}>
										{#if session.live.userImages}<div class="attach-strip">{#each session.live.userImages as u (u)}<img src={u} alt={$_("chatView.attachedImgAlt")} />{/each}</div>{/if}
										{#if session.live.userText}<p class="live-p">{session.live.userText}</p>{/if}
									</div>
								</div>
							</div>
						{/if}
						<!-- 엔진이 생성을 시작해야 AI 칸·"입력 중"을 띄운다 (보내자마자 뜨지 않게) -->
						{#if session.live.started}
						<div class="block ai sc-msg sc-msg-ai sc-msg-live" class:style-bubble={messageStyle === "bubble"} class:style-messenger={messageStyle === "messenger"}>
							{#if liveCharGutter}
								<div class="msg-gutter">
									<Avatar name={character?.name ?? "AI"} src={fileSrc(character?.avatar)} fit={character?.avatarFit} shape={liveCharShape} frameSrc={liveCharShape === "custom" ? fileSrc(theme.chat.charAvatarFrameImage) : null} size={liveGutterSize} />
									<span class="no sc-msg-no">#{session.messages.length + (session.live.userText || session.live.userImages ? 2 : 1)}</span>
								</div>
							{/if}
							<div class="msg-main" class:msg-bubble-col={messageStyle === "bubble"} class:msg-body={messageStyle === "messenger"}>
								<div class="who sc-msg-head"><b class="sc-msg-name">{character?.name ?? "AI"}</b><span class="stamp">{$_("chatView.generatingStamp")}</span></div>
								<div class:msg-card={messageStyle === "bubble"} class:msg-contents={messageStyle !== "bubble"}>
									{#if liveBlocks.length}
										<RichText blocks={liveBlocks} {images} />
									{:else}
										<div class="typing"><TypingIndicator name={character?.name ?? ""} /></div>
									{/if}
								</div>
							</div>
						</div>
						{/if}
					{/if}
				</article>
			{/if}
		</div>

		<div class="composer sc-composer" class:chrome-hidden={layout.narrow && layout.chromeHidden && !draft.trim()}>
			{#if session && conv && !selecting && plugins.on("phone")}
				<SceneSuggestion {conv} {session} />
			{/if}
			{#if pending.length}
				<div class="attach-strip pending-strip" aria-label={$_("chatView.attachStripAria")}>
					{#each pending as p, i (p.url)}
						<span class="thumb">
							<img src={p.url} alt={p.file.name} title={p.file.name} />
							<button type="button" aria-label={$_("chatView.removeAttachAria", { values: { name: p.file.name } })} onclick={() => unattach(i)}><X /></button>
						</span>
					{/each}
				</div>
			{/if}
		
			{#if session && plugins.on("slash")}
				<QuickReplyBar {session} {conv} getDraft={() => draft} setDraft={(v) => (draft = v)} bind:showAll={qrShowAll} />
			{/if}
			<form
				class="write"
				onsubmit={(e) => {
					e.preventDefault();
					void send();
				}}
			>
				<IconButton label={$_("chatView.plusMenuAria")} onclick={openPlus} disabled={!session || session.busy}><Plus /></IconButton>
				{#if session && plugins.on("ghostwrite")}
					<Ghostwrite bind:this={ghostRef} headless convId={session.convId} getDraft={() => draft} setDraft={(v) => (draft = v)} disabled={session.busy} />
				{/if}
				<Textarea class="sc-input" bind:value={draft} rows={1} autosize maxRows={8} placeholder={!layout.desktop ? $_("chatView.inputPlaceholderMobile") : appSetting.sendOnEnter ? $_("chatView.inputPlaceholderEnter") : $_("chatView.inputPlaceholderCtrlEnter")} aria-label={$_("chatView.inputAria")} readonly={!!session && ghost.isRunning(session.convId)} {onkeydown} {onpaste} onfocus={() => silentSend.register(sendSilentRef)} />
				{#if session && (session.busy || slashRuns.isRunning(session.convId) || ghost.isRunning(session.convId))}
					<!-- 대필·스크립트가 돌면 그것을 멈춤, 아니면 응답 생성 멈춤 -->
					<IconButton
						label={ghost.isRunning(session.convId) ? $_("extraTools.ghostStopAria") : slashRuns.isRunning(session.convId) ? $_("chatView.stopScriptAria") : $_("chatView.stopGenAria")}
						variant="solid"
						onclick={() => (session && ghost.isRunning(session.convId) ? ghost.cancel(session.convId) : session && slashRuns.isRunning(session.convId) ? slashRuns.stop(session.convId, session) : session?.cancel())}
					><Square /></IconButton>
				{:else}
					<IconButton class="sc-send-button" label={$_("chatView.sendAria")} variant="solid" type="submit" disabled={sending}><Send /></IconButton>
				{/if}
			</form>
		</div>
		<input
			bind:this={fileInput}
			type="file"
			accept="image/png,image/jpeg,image/webp,image/gif"
			multiple
			hidden
			onchange={(e) => {
				const input = e.currentTarget;
				attach(Array.from(input.files ?? []));
				input.value = "";
			}}
		/>
		<ContextMenu
			at={plusMenu}
			label={$_("chatView.plusMenuAria")}
			items={[
				{ label: $_("chatView.attachImgMenu"), icon: ImagePlus, disabled: pending.length >= MAX_ATTACH, onselect: () => fileInput?.click() },
				...(session && plugins.on("ghostwrite")
					? ghost.isRunning(session.convId)
						? [{ label: $_("extraTools.ghostStopAria"), icon: Square, onselect: () => session && ghost.cancel(session.convId) }]
						: [
								{ label: $_("extraTools.ghostTitle"), icon: PenLine, disabled: session.busy, onselect: () => ghostRef?.press() },
								...(ghost.canUndo(session.convId, draft)
									? [{ label: $_("extraTools.ghostUndoAria"), icon: Undo2, onselect: () => session && ghost.undo(session.convId, (v) => (draft = v)) }]
									: []),
							]
					: []),
				...(plugins.on("translate")
					? [{ label: $_("chatView.translateInputMenu"), icon: Languages, disabled: !draft.trim(), onselect: async () => (draft = await translateInput(draft).catch(() => draft)) }]
					: []),
				{ label: $_("chatView.continueMenu"), icon: FastForward, separator: true, onselect: () => session?.continueLast() },
				{
					label: $_("chatView.regenLastMenu"),
					icon: RefreshCw,
					disabled: session?.last?.role !== "assistant",
					onselect: () => session?.regenerate(true),
				},
				{ label: $_("chatView.multiDeleteMenu"), icon: ListChecks, separator: true, disabled: !session?.messages.length, onselect: startSelect },
				...(plugins.on("slash") && quickReplies.barHidden
					? [
							{ label: $_("extraTools.qrShowAllAria"), icon: Zap, separator: true, onselect: () => (qrShowAll = !qrShowAll) },
							{ label: $_("extraTools.qrShowBar"), icon: Eye, onselect: () => quickReplies.setBarHidden(false) },
						]
					: []),
				...(parentConv ? [{ label: $_("chatView.goParentMenu"), icon: CornerUpLeft, onselect: goParent }] : []),
			]}
			onclose={() => (plusMenu = null)}
		/>
	</section>

	{#if panel.open && conv && session}
		<SidePanel label={$_("chatView.sidePanelAria")}>
			<ChatPanel {conv} {session} {chapters} onjump={jumpFromPanel} oncard={cardFromMark} onopen={openAt} draft={{ get: () => draft, set: (v) => (draft = v) }} />
		</SidePanel>
	{/if}
	<SelectionMenu scroller={scroller} {conv} {session} characterName={character?.name} disabled={selecting} oncard={(c) => (card = c)} />
</div>

<TextCardDialog {card} {charId} {convId} onclose={() => (card = null)} />

<MoveConvDialog bind:conv={moving} />
<SentPromptDialog {prompt} messageIndex={prompt ? (session?.messages.indexOf(prompt.msg) ?? 0) : 0} onclose={() => (prompt = null)} />

<style>
	.earlier {
		display: block;
		margin: 0 auto var(--space-4);
		padding: var(--space-2) var(--space-4);
		border: 1px solid var(--border);
		border-radius: var(--radius-full, 999px);
		background: var(--surface);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.earlier small {
		color: var(--text-faint);
	}
	.chat {
		display: grid;
		grid-template-columns: 280px minmax(0, 1fr) var(--panel-width);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
	}
	.chat.no-list {
		grid-template-columns: minmax(0, 1fr) var(--panel-width);
	}
	.chat.no-panel {
		grid-template-columns: 280px minmax(0, 1fr);
	}
	.chat.no-list.no-panel {
		grid-template-columns: minmax(0, 1fr);
	}
	.reader {
		display: flex;
		flex-direction: column;
		min-width: 0;
		min-height: 0;
		background: var(--surface);
		position: relative;
	}
	.attach-strip {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-bottom: var(--space-2);
	}
	.attach-strip img {
		width: 72px;
		height: 72px;
		border-radius: var(--radius-md);
		object-fit: cover;
		box-shadow: 0 0 0 1px var(--border);
	}
	.pending-strip {
		margin: 0;
		padding: var(--space-2) var(--space-4) 0;
	}
	.thumb {
		position: relative;
	}
	.thumb button {
		position: absolute;
		top: -6px;
		right: -6px;
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: 50%;
		background: var(--text);
		color: var(--bg);
		cursor: pointer;
	}
	.thumb button :global(svg) {
		width: 12px;
		height: 12px;
	}
	.list-scrim {
		position: fixed;
		inset: 0;
		z-index: var(--z-drawer);
		background: rgb(0 0 0 / 0.4);
	}
	.list-drawer {
		position: fixed;
		top: 0;
		bottom: 0;
		left: 0;
		z-index: calc(var(--z-drawer) + 1);
		display: flex;
		width: min(88vw, 340px);
		padding-top: var(--safe-top);
		padding-bottom: var(--safe-bottom);
		background: var(--bg);
		box-shadow: var(--shadow-lg);
	}
	.list-drawer > :global(.convs) {
		flex: 1;
		width: 100%;
	}
	.selbar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin: var(--space-2) var(--space-3) 0;
		padding: var(--space-1) var(--space-2) var(--space-1) var(--space-3);
		border: 1px solid var(--accent);
		border-radius: var(--radius-md);
		background: var(--accent-soft);
		font-size: var(--text-sm);
		position: relative;
		z-index: var(--z-sticky);
	}
	.selbar .sp {
		flex: 1;
	}
	.scroll {
		flex: 1;
		overflow: auto;
		position: relative; /* 맨 뒤 파티클 층 위에 놓음 */
		z-index: 1;
	}
	.center {
		display: grid;
		place-items: center;
		height: 100%;
	}
	.text {
		max-width: var(--page-reading);
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-10);
		font-size: 15.5px;
		line-height: 1.85;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.empty {
		padding: var(--space-10) 0;
		text-align: center;
		color: var(--text-faint);
	}
	.chapter {
		display: flex;
		flex-direction: column;
		align-items: center;
		margin: var(--space-8) 0 var(--space-4);
		font-size: var(--text-xl);
		text-align: center;
		scroll-margin-top: var(--space-6);
	}
	.chapter:first-child {
		margin-top: 0;
	}
	.chapter span {
		font-size: var(--text-xs);
		color: var(--accent-text);
		letter-spacing: 0.2em;
		font-weight: 700;
	}
	/* 응답 만드는 중 (저장 전) */
	.block {
		margin: 0 calc(var(--space-3) * -1);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
	}
	.block p {
		white-space: pre-wrap;
	}
	.block.user {
		border-left: 3px solid var(--accent);
		border-radius: 0 var(--radius-md) var(--radius-md) 0;
		background: var(--accent-soft);
	}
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
	.block.style-bubble .msg-bubble-col {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.block.style-bubble .msg-card {
		width: 100%;
		min-width: 0;
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--border);
		border-radius: 4px var(--radius-lg) var(--radius-lg) var(--radius-lg);
		background: var(--surface);
		box-shadow: var(--shadow-sm);
	}
	.block.style-bubble.user .msg-card {
		border-color: color-mix(in oklab, var(--accent) 28%, var(--border));
		background: var(--accent-soft);
	}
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
	.block.style-messenger.user .who {
		justify-content: flex-end;
	}
	.block.style-messenger.user .live-p {
		max-width: min(86%, 600px);
		margin: 0;
		padding: 8px 14px;
		border: 1px solid color-mix(in oklab, var(--accent) 28%, var(--border));
		border-radius: 16px 4px 16px 16px;
		background: var(--accent-soft);
	}
	.block.style-messenger :global(.md) {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 6px;
		width: 100%;
	}
	.block.style-messenger :global(.md > *),
	.block.style-messenger :global(.ui-html),
	.block.style-messenger :global(.html),
	.block.style-messenger :global(.illust),
	.block.style-messenger :global(.cg),
	.block.style-messenger .attach-strip {
		max-width: min(86%, 600px);
	}
	.block.style-messenger :global(.cg) {
		margin: inherit;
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
	.pending {
		opacity: 0.75;
	}
	.who {
		display: flex;
		align-items: baseline;
		gap: var(--space-2);
		min-height: 28px;
		font-size: var(--text-xs);
		color: var(--text-muted);
		line-height: 1.4;
	}
	.no,
	.stamp {
		color: var(--text-faint);
	}
	.typing {
		padding: var(--space-2) 0;
	}
	.composer {
		position: relative; /* 맨 뒤 파티클 층 위에 놓음 */
		z-index: 1;
		display: flex;
		flex-direction: column;
		max-width: var(--page-narrow);
		width: 100%;
		margin: 0 auto;
		/* 숨김 애니메이션용 상한. 첨부 줄 + 빠른 답장 + 긴 글이 이보다 크면 대화 위로 넘치지 않고 입력창 안에서 스크롤 (M97-8) */
		max-height: min(60dvh, 560px);
		overflow-y: auto;
		overscroll-behavior: contain;
		transition: max-height 180ms ease, opacity 150ms ease, padding 180ms ease, border-color 150ms ease;
	}
	.composer.chrome-hidden {
		max-height: 0;
		opacity: 0;
		padding-top: 0;
		padding-bottom: 0;
		border-top-color: transparent;
		overflow: hidden;
		pointer-events: none;
	}

	.write {
		display: flex;
		align-items: flex-end;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-4) var(--space-4);
	}
	.write :global(.textarea),
	.write :global(textarea) {
		flex: 1;
	}
	.write :global(textarea) {
		resize: none;
		border-radius: var(--radius-lg);
	}

	/* 배경 이미지가 설정된 경우: body의 고정 배경을 그대로 비추고 가림막은 개별 메시지 버블에 적용 */
	:global(:root[data-bg-image]) .reader {
		background: transparent;
		isolation: isolate;
	}
	:global(:root[data-bg-image]) .text {
		min-height: 100%;
		background: transparent;
	}
	:global(:root[data-bg-image]) .scroll,
	:global(:root[data-bg-image]) .composer {
		position: relative;
		z-index: 1;
	}
	:global(:root[data-bg-image]) .earlier {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 62%, transparent);
		border-color: color-mix(in oklab, var(--text) 16%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
	:global(:root[data-bg-image]) .block.user {
		border: 1px solid color-mix(in oklab, var(--text) 16%, transparent);
		border-radius: var(--radius-lg);
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 54%, transparent);
		backdrop-filter: blur(12px);
		-webkit-backdrop-filter: blur(12px);
	}
	:global(:root[data-bg-image]) .write :global(textarea) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 66%, transparent);
		border-color: color-mix(in oklab, var(--text) 18%, transparent);
		backdrop-filter: blur(14px);
		-webkit-backdrop-filter: blur(14px);
		box-shadow: 0 4px 24px rgb(0 0 0 / 0.16);
	}
	:global(:root[data-bg-image]) .write :global(textarea:focus) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 78%, transparent);
		border-color: var(--accent);
	}
	:global(:root[data-bg-image]) .write > :global(.icon-btn:not(.solid)) {
		background: color-mix(in oklab, var(--bg-solid, var(--bg)) 54%, transparent);
		border: 1px solid color-mix(in oklab, var(--text) 14%, transparent);
		backdrop-filter: blur(10px);
		-webkit-backdrop-filter: blur(10px);
	}
</style>
