<script lang="ts">
	import CharacterStickers from "./CharacterStickers.svelte";
	import { ArrowRightLeft } from "@lucide/svelte";
	import { incoming } from "./incoming.svelte";
	import PhoneCall from "./PhoneCall.svelte";
	import CallTranscript from "./CallTranscript.svelte";
	import { callMeta, callRecords, callDuration, type CallRecord, type CallTimes } from "./callHistory";
	import { Phone, PhoneIncoming, PhoneOutgoing, Search, ChevronUp, ChevronDown } from "@lucide/svelte";
	import ScheduleDot from "./ScheduleDot.svelte";
	import { phoneSchedule } from "./schedule.svelte";
	import { remoteTyping } from "./typing.svelte";
	import { ensurePhoneOptions, phoneOptions } from "./phoneOptions.svelte";
	import { layout } from "$app/layout.svelte";
	import { openChatWindow } from "$app/windows/open";
	import { AppWindow, Palette, PanelRight, Scissors, Bell, BellOff, Pin, Settings, Star } from "@lucide/svelte";
	import PhoneSpecialBubble from "./PhoneSpecialBubble.svelte";
	import PhonePlusTray from "./PhonePlusTray.svelte";
	import PhoneTransferDialog from "./PhoneTransferDialog.svelte";
	import PhoneCaptureBar from "./PhoneCaptureBar.svelte";
	import PhoneApiDialog from "./PhoneApiDialog.svelte";
	import StickerPicker from "./StickerPicker.svelte";
	import { stickerLine, type Sticker } from "./stickers.svelte";
	import { silentSend } from "$app/silentSend.svelte";
	import { onDestroy } from "svelte";
	import { transferLine } from "./extras";
	import { IconButton } from "$shared/ui";
	import { arrivedAt, isHiddenReply, lifeOf } from "./life";
	import { _ } from "svelte-i18n";
	import { getAppLocale } from "$lib/utils/i18n";
	import { regexVersion } from "$shared/stores/regexVersion.svelte";
	import { onMount, tick } from "svelte";
	import { ChevronLeft, ChevronsDownUp, ChevronsUpDown, Copy, ExternalLink, Eye, EyeOff, FileSearch, ImagePlus, Languages, LogOut, Menu, Pencil, Plus, RefreshCw, Send, Square, Trash2, UserPlus, UserRoundPen, Users, Volume2, X } from "@lucide/svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";
	import { plugins } from "$shared/stores/plugins.svelte";
	import Ghostwrite from "$features/ghost/Ghostwrite.svelte";
	import { ghost } from "$features/ghost/ghost.svelte";
	import { drawMessage, generatedImagesOf, speak, speech, translateMessage, translationOf } from "$shared/stores/aiTools.svelte";
	import { Avatar, Button, ContextMenu, Dialog, HtmlView, Textarea, type MenuItem } from "$shared/ui";
	import { renderMedia } from "$shared/html/media";
	import { htmlWithBreaks, sanitizeHtml } from "$shared/html/sanitize";
	import { captureBackdrop, selectCaptureRange } from "./capture";
	import { userFontEmbedCss } from "$shared/ui/userFont";
	import { call, commands } from "$shared/ipc/client";
	import { IMAGE_FILES, pickFiles, saveTo } from "$shared/ipc/dialog";
	import { fileSrc, imageSrc } from "$shared/ipc/file";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { theme } from "$app/theme.svelte";
	import { nav } from "$app/nav.svelte";
	import { library, type Conversation } from "$features/character/library.svelte";
	import { ChatSession, metaOf, type Message } from "$features/character/session.svelte";
	import { toBlocks } from "$features/character/format";
	import { cgVariants, lookupCg, pickVariants } from "$features/character/cgVariants";
	import RichText from "$features/character/RichText.svelte";
	import SelectionMenu, { type CardInput } from "$features/character/SelectionMenu.svelte";
	import TextCardDialog from "$features/character/TextCardDialog.svelte";
	import SentPromptDialog from "$features/character/SentPromptDialog.svelte";
	import ThemePanel from "$features/character/ThemePanel.svelte";
	import type { ChatBookmark } from "$features/character/bookmarks";
	import { findTextRange } from "$features/character/highlight";
	import { bubbles, lookup, parsePeek, phone, wallpaperCss, type BubbleLine } from "./phone.svelte";
	import { chatPhone, deleteRoom, groupCandidates, groupMembers, groupWithOwner, hostedOwner, leaveRoom, memberLook, roomLook, setGroupMembers, type GroupMember, type Look } from "./chatPhone.svelte";
	import PhoneGroupDialog from "./PhoneGroupDialog.svelte";
	import PhoneProfile, { type ProfileTarget } from "./PhoneProfile.svelte";
	import { splitSpeakers } from "./speakers";
	import TypingIndicator from "$features/character/TypingIndicator.svelte";
	import { isSlash, runSlash, slashQueue } from "$features/slash/commands";
	import QuickReplyList from "$features/slash/QuickReplyList.svelte";
	import { slashRuns } from "$features/slash/running.svelte";
	import { registerComposer } from "$shared/html/bridge";
	import StatusWindow from "$features/status/StatusWindow.svelte";
	import { isStatusPin } from "$features/status/pin";
	import MemoryBoard from "$features/memory/MemoryBoard.svelte";
	import { panel } from "$app/panel.svelte";
	import { changeScene, returnToChat } from "./changeScene";
	import SceneSuggestion from "./SceneSuggestion.svelte";
	import { openConversation } from "$app/openConversation";

	// windowed: 대화방 창(5-I-3) — 뒤로 단추 대신 창 단추
	let {
		conv,
		onback,
		session: given,
		windowed = false,
		embedded = false,
		onopenpanel,
	}: { conv: Conversation; onback: () => void; session?: ChatSession; windowed?: boolean; embedded?: boolean; onopenpanel?: () => void } = $props();
	/** 방 머리 톱니: 폰 API 창 (M47-3) */
	let statusPreview = $state<BubbleLine | null>(null);
	let gifting = $state(false);
	let inCall = $state(false);
	let incomingId = $state<string>();
	let transcript = $state.raw<CallRecord | null>(null);
	let historyScroll = 0;

	async function closeTranscript() {
		transcript = null;
		await tick();
		if (scroller) scroller.scrollTop = historyScroll;
	}
	let apiDialog = $state(false);

	// 폰 화면이 만든 세션을 같이 씀 (오른쪽 패널의 목차·컨텍스트도 같은 메시지를 봄)
	// svelte-ignore state_referenced_locally
	const session = given ?? new ChatSession(conv.id);
	// 상대(연락처)와 나(폰 주인). 대화방 폰은 전역 폰 주인과 상관없이 그 대화방의 페르소나가 주인
	const hosted = $derived(!!conv.hostConversationId);
	/** 단체 채팅방(M68)이면 멤버 */
	const group = $derived(groupMembers(library.conversation(conv.id) ?? conv));
	const memberLooks = $derived((group ?? []).map(memberLook).filter((x) => !!x));
	/** 나를 뺀 단체 채팅방 (M69): 멤버끼리 대화하고 나는 지켜보기만 — 입력칸 대신 "이어 보기" */
	const watching = $derived(!!group && !groupWithOwner(library.conversation(conv.id) ?? conv));
	const ch = $derived(roomLook(library.conversation(conv.id) ?? conv));
	/** 상대가 없는 전역 폰 대화 (M52-5): "알 수 없음"으로 지난 대화만 본다 */
	const orphan = $derived(!hosted && !ch);
	/** HTML 플러그인: 코드 블록 밖 HTML도 말풍선에 그림 (일반 대화와 같은 규칙) */
	const htmlOn = $derived(plugins.on("html"));

	$effect(() => {
		if (embedded || windowed || !ch || group || foreign || session.loading || session.busy || inCall || !incoming.accepted) return;
		const id = incoming.take(conv.id);
		if (!id) return;
		incomingId = id;
		transcript = null;
		profileTarget = null;
		inCall = true;
	});
	/** 상대의 지금 일과 (방 제목 아래 줄). 대화방 안의 폰은 그 화면이 연락처 전체를 받으므로,
	 *  전역 폰 화면·따로 연 창에서 연 방만 (대화방 폰 상대는 전역 연락처에 없어 따로 받아야 함) */
	// 대화방 폰의 출연진은 그 대화방 몫 일과가 있으면 그것 (M97-12)
	const partnerKey = $derived(ch ? phoneSchedule.keyIn(ch.kind, ch.id, conv.hostConversationId) : null);
	$effect(() => {
		if (embedded || !partnerKey || !plugins.on("schedule")) return;
		return phoneSchedule.track([partnerKey]);
	});
	const me = $derived(hosted ? hostedOwner(conv) : phone.owner);
	/** 이 방을 보는 나: 대화방 안 폰이면 그 대화방의 지금 페르소나, 전역 폰이면 폰 주인 페르소나 */
	const viewer = $derived.by(() => {
		if (!hosted) return null;
		const o = phone.prefs.owner;
		if (!embedded && o?.kind === "persona") return o.id;
		const host = library.conversation(conv.hostConversationId ?? "");
		return host ? library.convPersonaId(host) : null;
	});
	/** 다른 페르소나가 쓴 대화방 폰 기록: 그 페르소나는 상대처럼 보이고 지난 대화만 본다 */
	const foreign = $derived.by(() => {
		const p = (library.conversation(conv.id) ?? conv).personaId;
		return !!p && !!viewer && p !== viewer;
	});
	const ownerWho = $derived(hosted ? (me ? { kind: me.kind, id: me.id } : null) : phone.prefs.owner);
	const characterPhone = $derived(!hosted && phone.isCharacterPhone);
	/** 대화방 폰이면 그 대화방 (전역 폰 화면에서 열었을 때 "대화방으로 이동") */
	const hostConv = $derived(conv.hostConversationId ? library.conversation(conv.hostConversationId) : undefined);
	/** 대화방으로 가서 오른쪽 패널의 폰 탭에서 이 폰 대화를 연다 */
	function goToHost() {
		if (hostConv) {
			session.dismissSceneOffer();
			returnToChat(hostConv);
		}
	}
	// 단체 채팅방(M68)은 AI가 `이름: 메시지` 줄로 답하므로 늘 사람별 말풍선으로. 테마의 "멀티 프로필 그림"을 켜도 나눔
	const multi = $derived(!!group || theme.chat.showMultiCharAvatars);
	/** 이 방의 멤버 (나 빼고): 단체 채팅방은 멤버 목록, 개인 채팅방은 상대 한 사람. 개인 채팅방에 초대하면 그 방이 그대로 여러 명 방이 됨 */
	const roomMembers = $derived<GroupMember[] | null>(group ?? (ch && ch.kind !== "group" ? [{ kind: ch.kind, id: ch.id }] : null));
	/** 멤버 초대·내보내기 (M68) */
	let groupEdit = $state<Look[] | null>(null);
	async function openGroupEdit() {
		groupEdit = await groupCandidates(conv.hostConversationId ?? null);
	}
	/** 말한 사람의 그림: 대화 상대 → 같은 이름의 캐릭터 카드 → 이름 첫 글자.
	 *  폰은 정해진 프로필 그림을 쓴다 — `이름|감정` 말머리의 감정 그림은 쓰지 않음 (5-F-2-8) */
	function speakerLook(name: string | undefined) {
		if (foreign && me && name === me.name) return { name: me.name, avatar: me.avatar, avatarFit: me.avatarFit, color: me.color ?? undefined };
		if (!name || name === ch?.name) return { name: ch?.name ?? (orphan ? $_("phoneUi.unknownContact") : "?"), avatar: ch?.avatar ?? null, avatarFit: ch?.avatarFit ?? null, color: ch?.color };
		const m = memberLooks.find((x) => x.name === name);
		if (m) return { name, avatar: m.avatar, avatarFit: m.avatarFit, color: m.color ?? undefined };
		const c = library.characterByName(name);
		return { name, avatar: c?.avatar ?? null, avatarFit: c?.avatarFit ?? null, color: undefined };
	}
	/** 답장 한 개 → 말한 사람별 묶음 (단체 대화가 아니면 대화 상대 하나) */
	function speakers(text: string): { speaker?: string; text: string }[] {
		return multi ? splitSpeakers(text, (group ? memberLooks[0]?.name : ch?.name) ?? "") : [{ text }];
	}
	const imgChar = $derived(ch?.kind === "character" ? ch.id : null);
	const imageVariants = $derived(
		imgChar
			? cgVariants(
					(library.images[imgChar] ?? []).map((i) => ({ key: i.key, src: imageSrc(i) ?? null, folder: i.folder })),
					!!appSetting.value?.cgGroupVariants,
					library.assetVersion[imgChar] ?? null,
				)
			: {},
	);
	const images = $derived(pickVariants(imageVariants, conv.id));
	let draft = $state("");
	let scroller: HTMLDivElement | undefined = $state();
	/** 입력창 아래 트레이 상태 (상호 배타: 셋이 동시에 열릴 수 없다) */
	type ComposerTray = "closed" | "plus" | "sticker" | "qr";
	let tray = $state<ComposerTray>("closed");
	const plusOpen = $derived(tray === "plus");
	const stickerOpen = $derived(tray === "sticker");
	const qrOpen = $derived(tray === "qr" && plugins.on("slash"));
	const trayOpen = $derived(plusOpen || stickerOpen || qrOpen);
	/** 전송 모드 (상호 배타: 몰래 보내기와 사칭 모드가 동시에 켜질 수 없다) */
	type SendMode = "normal" | "silent" | "impersonating";
	let sendMode = $state<SendMode>("normal");
	const silent = $derived(sendMode === "silent");
	const impersonating = $derived(sendMode === "impersonating");
	/** 단축키 몰래 보내기 (5-L-3): 이번 한 번만 (상태를 임시로 뒤집지 않아 경합 없음) */
	async function sendSilentlyOnce() {
		if (inCall || transcript || session.busy || (!draft.trim() && !pendingImages.length)) return;
		await send({ silentOnce: true });
	}
	const sendSilentlyOnceRef = () => void sendSilentlyOnce();
	// 대화방 패널 안의 폰(embedded)은 입력칸을 누를 때만 단축키를 가져간다 (대화 입력칸이 먼저)
	// svelte-ignore state_referenced_locally
	const unregisterSilent = embedded ? () => {} : silentSend.register(sendSilentlyOnceRef);
	onDestroy(unregisterSilent);
	/** 송금 (5-K-2): 금액·메모를 받아 카드 줄을 보냄 (몰래 보내기면 저장만) */
	let transferOpen = $state(false);
	// 캡처 (5-K-4, ADR-039 ④): 메시지를 골라 한 장의 PNG로 갤러리(폰 사진첩)에. 이름·프로필 숨기기 선택
	let capturing = $state(false);
	let picked = $state.raw<ReadonlySet<string>>(new Set());
	let anon = $state(false);
	let shooting = $state(false);
	const mediaAllowed = $derived(appSetting.value?.allowExternalMedia ?? false);
	const renderBubble = (text: string) => renderMedia(sanitizeHtml(text), mediaAllowed);
	const pickedCount = $derived(picked.size);
	function startCapture() {
		tray = "closed";
		editingId = null;
		capturing = true;
		picked = new Set();
	}
	// 같은 메시지도 화자와 줄마다 별개의 말풍선이다. 접힌 표시 줄은 -1로 구분한다.
	function captureAttrs(r: Row, index = -1) {
		if (!capturing || !r.msg || r.pending) return {};
		const id = JSON.stringify([r.key, index]);
		return { "data-capture-id": id, "data-picked": picked.has(id) ? "true" : undefined };
	}
	function pickFrom(e: MouseEvent) {
		if (!capturing) return;
		e.preventDefault();
		e.stopPropagation();
		const id = (e.target as Element).closest<HTMLElement>(".line[data-capture-id]")?.dataset.captureId;
		if (!id || shooting || !scroller) return;
		const order = Array.from(scroller.querySelectorAll<HTMLElement>(".line[data-capture-id]"), (line) => line.dataset.captureId!);
		picked = selectCaptureRange(order, picked, id);
	}
	function endCapture() {
		capturing = false;
		picked = new Set();
		anon = false;
	}
	/** 고른 말풍선을 PNG(data URL)로 (5-K-4·5-M-5): 모바일 폭(`--capture-width`), 고른 말풍선이 걸친 날짜 줄도 함께 */
	async function shoot(): Promise<string | null> {
		const root = scroller;
		if (!root || !pickedCount || shooting) return null;
		const scrollTop = root.scrollTop;
		shooting = true;
		await tick();
		// 날짜 줄: 고른 메시지 앞의 가장 가까운 것만 남김
		const kept: Element[] = [];
		let lastDate: Element | null = null;
		for (const el of root.querySelectorAll(":scope > .date, .line[data-picked]")) {
			if (el.classList.contains("date")) lastDate = el;
			else if (lastDate && !kept.includes(lastDate)) {
				lastDate.classList.add("keep-date");
				kept.push(lastDate);
			}
		}
		const old = root.getAttribute("style") ?? "";
		try {
			const { toPng } = await import("html-to-image");
			// 배경: 지금 보이는 그대로 (대화방 배경 그림·어둡게 한 막·배경색). 스크롤 영역은 투명이라 위로 올라가며 찾는다
			const back = captureBackdrop(root);
			const fontEmbedCSS = await userFontEmbedCss();
			// 폭은 모바일 폭, 높이는 고른 메시지만 남긴 내용 높이
			root.style.flex = "none";
			if (back.image) {
				root.style.backgroundImage = back.image;
				root.style.backgroundSize = back.size;
				root.style.backgroundPosition = back.position;
				root.style.backgroundRepeat = back.repeat;
			}
			root.style.width = "var(--capture-width)";
			root.style.height = "auto";
			root.style.overflow = "visible";
			await tick();
			return await toPng(root, {
				pixelRatio: 2,
				filter: (node) => !(node instanceof HTMLElement && getComputedStyle(node).display === "none"),
				// 기본 웹 글꼴(CDN의 큰 한글 글꼴)을 넣으면 수십 초 걸려 빼고, 사용자가 고른 글꼴(테마)만 넣는다
				...(fontEmbedCSS ? { fontEmbedCSS } : { skipFonts: true }),
				width: root.offsetWidth,
				height: root.scrollHeight,
				backgroundColor: back.color || "#ffffff",
			});
		} finally {
			root.setAttribute("style", old);
			for (const d of kept) d.classList.remove("keep-date");
			shooting = false;
			await tick();
			root.scrollTop = scrollTop;
		}
	}
	const captureName = () => `capture_${new Date().toISOString().slice(0, 19).replace(/[-:T]/g, "")}.png`;
	/** 폰 사진첩(갤러리)에 */
	async function captureToGallery() {
		const png = await shoot();
		if (!png) return;
		const o = ownerWho;
		// 대화방 폰은 그 대화방 폰의 사진첩으로 (전역 폰 사진첩과 섞이지 않게)
		const album = conv.hostConversationId ? `room:${conv.hostConversationId}` : o ? `${o.kind}:${o.id}` : null;
		await call(commands.savePhoneCapture(conv.id, png, album), { source: "phone" });
		toasts.success($_("phoneUi.captureSaved"));
		endCapture();
	}
	/** 그림 파일로 내려받기 (저장 위치 고르기) */
	async function captureDownload() {
		const png = await shoot();
		if (!png) return;
		const b64 = png.split(",")[1] ?? "";
		const done = await saveTo(captureName(), [IMAGE_FILES], async (path) => {
			await call(commands.savePngFile(path, b64), { source: "phone" });
			return true;
		});
		if (!done) return;
		toasts.success($_("phoneUi.captureDownloaded"));
		endCapture();
	}
	/** 클립보드에 복사 */
	async function captureCopy() {
		const png = await shoot();
		if (!png) return;
		try {
			const blob = await (await fetch(png)).blob();
			await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
			toasts.show({ tone: "success", message: $_("phoneUi.captureCopied"), log: false });
			endCapture();
		} catch (e) {
			toasts.error($_("phoneUi.captureCopyFailed"), String(e));
		}
	}
	async function sendSticker(s: Sticker) {
		tray = "closed";
		// 뜻이 있으면 줄에 같이 (5-L-1)
		draft = [draft.trim(), stickerLine(s)].filter(Boolean).join("\n");
		await send();
	}
	async function sendTransfer(amount: number, memo: string) {
		if (!(amount > 0)) return;
		draft = [draft.trim(), transferLine(amount, memo)].filter(Boolean).join("\n");
		await send();
	}
	/** 첨부할 이미지 경로 목록 */
	let pendingImages = $state<string[]>([]);
	/** 숨긴 메시지 id, 화면 표시 여부 */
	let hidden = $state<Record<string, boolean>>({});
	/** 접은 메시지 id */
	let folded = $state<Record<string, boolean>>({});
	/** 인라인 편집 중인 메시지 id와 초안 */
	let editingId = $state<string | null>(null);
	let editDraft = $state("");
	/** 이미지 카드 다이얼로그 */
	let card = $state<CardInput | null>(null);
	/** 보낸 컨텍스트 보기 다이얼로그 */
	let promptView = $state<{ msg: Message; data: Awaited<ReturnType<ChatSession["sentPrompt"]>> | null } | null>(null);
	/** 인스타그램 스타일 캐릭터 개인 페이지 (아바타 클릭 시 폰 내부에서 열림) */
	let profileTarget = $state<ProfileTarget | null>(null);
	function openProfilePage(speakerName?: string) {
		if (foreign && me && speakerName === me.name) {
			profileTarget = { key: `persona:${me.id}`, name: me.name, avatar: me.avatar, avatarFit: me.avatarFit, color: me.color, who: { kind: "persona", id: me.id } };
			return;
		}
		const member = speakerName ? memberLooks.find((x) => x.name === speakerName) : undefined;
		if (member) {
			profileTarget = {
				key: `${member.kind}:${member.id}`,
				name: member.name,
				avatar: member.avatar,
				avatarFit: member.avatarFit,
				color: member.color,
				who: member.kind === "character" ? { kind: "character", id: member.id } : undefined,
			};
			return;
		}
		if (speakerName && speakerName !== ch?.name) {
			const c = library.characters.find((x) => x.name === speakerName);
			if (c) {
				profileTarget = {
					key: `character:${c.id}`,
					name: c.name,
					avatar: c.avatar,
					avatarFit: c.avatarFit ?? null,
					color: c.color ?? null,
					who: { kind: "character", id: c.id },
				};
				return;
			}
			profileTarget = {
				key: `speaker:${conv.id}:${speakerName}`,
				name: speakerName,
				avatar: null,
			};
			return;
		}
		if (!ch || ch.kind === "group") return;
		profileTarget = {
			key: `${ch.kind}:${ch.id}`,
			name: ch.name,
			avatar: ch.avatar,
			avatarFit: ch.avatarFit,
			color: ch.color,
			who: ch.kind === "cast" ? undefined : { kind: ch.kind, id: ch.id },
		};
	}

	export function getDraft() {
		return draft;
	}
	export function setDraft(v: string) {
		draft = v;
	}
	export async function jumpTo(id: string, mark?: ChatBookmark) {
		await tick();
		const block = scroller?.querySelector<HTMLElement>(`#msg-${CSS.escape(id)}`) ?? document.getElementById(`msg-${id}`);
		const hit = block && mark ? findTextRange(block, mark.text) : null;
		const target = hit ? (hit.startContainer.parentElement ?? block) : block;
		target?.scrollIntoView({ behavior: "smooth", block: hit ? "center" : "start" });
	}
	export function openCard(mark: ChatBookmark) {
		const m = session.messages.find((x) => x.id === mark.messageId);
		card = { text: mark.text, speaker: m?.name ?? (m?.role === "assistant" ? ch?.name : me?.name), time: m?.createdAt };
	}

	// 대화방 창 (5-I-3): 맨 위 고정. 다른 창에서 받는 중이면 "입력 중…" (데스크톱에서만 듣는다)
	let pinned = $state(false);
	async function togglePin() {
		pinned = !pinned;
		if (__IS_TAURI__) {
			const { getCurrentWindow } = await import("@tauri-apps/api/window");
			await getCurrentWindow().setAlwaysOnTop(pinned);
		}
	}
	const otherWindowTyping = $derived(layout.desktop && !session.live && !session.busy && remoteTyping.busy(conv.id));

	onMount(async () => {
		if (layout.desktop) remoteTyping.listen();
		ensurePhoneOptions();
		void appSetting.load();
		if (imgChar && !library.images[imgChar]) void library.loadImages(imgChar);
		await session.load();
		phone.markRead(conv.id);
		await scrollDown();
	});

	async function scrollDown() {
		await tick();
		scroller?.scrollTo({ top: scroller.scrollHeight });
	}
	// 화면용 글 (표시용 정규식·이름)
	$effect(() => {
		void session.messages.map((m) => m.content);
		const key = `${regexVersion.n}`;
		if (!session.busy) void session.refreshDisplay(key);
	});

	// 답장이 들어오는 동안 아래로 따라감
	$effect(() => {
		void session.live?.text;
		void session.messages.length;
		void scrollDown();
	});

	async function done() {
		phone.markRead(conv.id);
		phone.setPreview(conv.id, session.messages);
	}
	async function pickImages() {
		const paths = await pickFiles([IMAGE_FILES], true);
		if (!paths.length) return;
		const imported = await call(commands.importGalleryImages(paths), { source: "phone" });
		const savedPaths = imported.map((i) => i.path).filter(Boolean);
		if (!savedPaths.length) return;
		pendingImages = [...pendingImages, ...savedPaths].slice(0, 6);
		tray = "closed";
	}
	function removePendingImage(i: number) {
		pendingImages = pendingImages.filter((_, j) => j !== i);
	}
	async function send(opts: { silentOnce?: boolean } = {}) {
		const text = draft.trim();
		const imgs = [...pendingImages];
		if ((!text && !imgs.length) || session.busy) return;
		if (slashRuns.isRunning(session.convId)) return;
		draft = "";
		pendingImages = [];
		tray = "closed";
		// 사칭 모드: 상대방(assistant) 역할로 메시지를 직접 추가
		if (!opts.silentOnce && impersonating) {
			sendMode = "normal";
			const saved = await call(
				commands.appendMessage({
					conversationId: conv.id,
					seq: (session.last?.seq ?? 0) + 1,
					role: "assistant",
					name: ch?.name ?? conv.title,
					content: text,
					characterId: ch?.kind === "character" ? ch.id : null,
					meta: {
						sender: { type: "assistant", name: ch?.name ?? conv.title, id: ch?.id ?? null },
						impersonated: true,
						...(imgs.length ? { attachments: imgs } : {}),
					},
				}),
				{ source: "phone" },
			);
			session.messages = [...session.messages, saved];
			await library.refresh(conv.id);
			await done();
			return;
		}
		// 몰래 보내기: 내 말로 저장만 (다음 응답·선톡 때 기록에 들어감)
		if (opts.silentOnce || silent) {
			const o = ownerWho;
			const saved = await call(
				commands.appendMessage({
					conversationId: conv.id,
					seq: (session.last?.seq ?? 0) + 1,
					role: "user",
					name: me?.name ?? null,
					content: text,
					characterId: null,
					meta: {
						sender: { type: "user", name: me?.name ?? null, id: o?.id ?? null, kind: o?.kind ?? null },
						silent: true,
						...(imgs.length ? { attachments: imgs } : {}),
					},
				}),
				{ source: "phone" },
			);
			session.messages = [...session.messages, saved];
			await library.refresh(conv.id);
			await done();
			return;
		}
		// 슬래시 커맨드 (코어 플러그인 slash): 대화 화면과 같이 메시지로 보내지 않고 스크립트로 (5-E-20-6-13)
		if (plugins.on("slash") && !imgs.length && isSlash(text)) {
			await runSlash(text, session, { input: "", setInput: (v) => (draft = v) });
			await done();
			return;
		}
		await session.send(text, imgs, imgs.map((p) => fileSrc(p) ?? ""), ghost.takeUsed(session.convId), "phone");
		await done();
	}

	// ---- HTML 블록의 선택지 → 입력칸 / 보내기 / 슬래시(triggerSlash) — 대화 화면과 같은 규칙 ----
	const queueSlash = slashQueue();
	$effect(() => {
		// 대화방 패널 안의 폰은 HTML 선택지를 가져가지 않는다 (대화 화면의 것)
		if (embedded || inCall || transcript) return;
		return registerComposer(({ action, text }) => {
			if (action === "slash") return queueSlash(text, session, () => ({ input: draft, setInput: (v) => (draft = v) }));
			draft = text;
			if (action === "send" && !session.busy) void send();
		});
	});
	/** 스크립트가 이 대화에서 도는 중 (보내기 자리가 멈추기로) */
	const scriptRunning = $derived(slashRuns.isRunning(session.convId));
	/** 내 메시지 없이 답장만 더 받기 */
	async function nudge() {
		if (session.busy) return;
		await session.send("", [], [], false, "phone");
		await done();
	}
	/** 엿보기: 두 사람 몫을 AI가 이어서 씀 */
	async function peek() {
		if (session.busy) return;
		await session.peek();
		await done();
	}
	async function again() {
		await session.regenerate(false);
		await done();
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
		if (appSetting.sendOnEnter || e.ctrlKey || e.metaKey) {
			e.preventDefault();
			void send();
		}
	}

	// ---- 화면에 그릴 줄 ----
	interface Row {
		key: string;
		kind: "date" | "msg";
		record?: CallRecord;
		date?: string;
		mine?: boolean;
		msg?: Message;
		lines?: BubbleLine[];
		time?: string;
		/** 같은 사람이 이어서 보내면 이름·아바타 생략 */
		cont?: boolean;
		/** 단체 대화에서 말한 사람 (없으면 대화 상대) */
		speaker?: string;
		pending?: boolean;
	}
	const dateLoc = $derived(getAppLocale() === "en" ? "en-US" : "ko-KR");
	const day = (t: number) => new Date(t).toLocaleDateString(dateLoc, { year: "numeric", month: "long", day: "numeric", weekday: "long" });
	const hm = (t: number) => new Date(t).toLocaleTimeString(dateLoc, { hour: "numeric", minute: "2-digit" });

	// ---- 폰 생활감 (5-A-5, ADR-036): 늦게 오는 답·읽음·읽씹·반응 ----
	/** 지금 시각 — 다음에 보일·읽힐 시각에만 다시 잰다 (늘 돌지 않음) */
	let now = $state(Date.now());
	const nextAt = $derived.by(() => {
		let next = Infinity;
		for (const m of session.messages) {
			const i = lifeOf(m);
			const r = (m.meta as { reactionAt?: number } | null)?.reactionAt;
			for (const t of [i.deliverAt, i.readAt, r]) if (typeof t === "number" && t > now && t < next) next = t;
		}
		return Number.isFinite(next) ? next : null;
	});
	$effect(() => {
		const t = nextAt;
		if (t == null) return;
		const id = setTimeout(() => {
			now = Date.now();
			// 방에 있는 동안 도착한 답은 읽은 것
			phone.markRead(conv.id);
			phone.setPreview(conv.id, session.messages);
			void scrollDown();
		}, Math.max(500, t - Date.now() + 50));
		return () => clearTimeout(id);
	});
	/** 답이 늦게 올 수 있는 상대인가 (답장 반응은 늘 켜짐) — 다른 창의 받는 중 표시를 띄우지 않는다 (ADR-038) */
	const lifeOn = $derived(!!ch?.id && !hosted && !group);
	const hiddenReply = (m: Message) => isHiddenReply(m, now);
	/** 내 말에 붙은 반응 (읽은 뒤에 보임) */
	const reactionOf = (m: Message | undefined) => {
		const meta = m?.meta as { reaction?: string; reactionAt?: number } | null | undefined;
		return meta?.reaction && (meta.reactionAt ?? 0) <= now ? meta.reaction : null;
	};

	const roomMeta = $derived(
		((library.conversation(conv.id) ?? conv).meta ?? {}) as {
			phoneCalls?: Record<string, CallTimes>;
			chatMuted?: boolean;
			chatFavorite?: boolean;
			phoneWallpaper?: string | null;
			phoneWallpaperOpacity?: number | null;
			phoneWallpaperScrimColor?: string | null;
			/** 이 대화방에서 쓸 이모티콘 팩 (없으면 모든 팩) */
			phoneStickerPacks?: string[] | null;
		},
	);
	const records = $derived(callRecords(session.messages, roomMeta.phoneCalls));
	const rows = $derived.by(() => {
		const out: Row[] = [];
		let lastDay = "";
		let lastSide: boolean | null = null;
		let lastSpeaker: string | undefined;
		const live = session.live;
		const push = (r: Omit<Row, "kind" | "key"> & { key: string; at: number }) => {
			const d = day(r.at);
			if (d !== lastDay) {
				out.push({ key: `d${r.at}`, kind: "date", date: d });
				lastDay = d;
				lastSide = null;
			}
			out.push({ ...r, kind: "msg", cont: lastSide === r.mine && lastSpeaker === r.speaker, time: hm(r.at) });
			lastSide = r.mine ?? null;
			lastSpeaker = r.speaker;
		};
		for (const m of session.messages) {
			if (hiddenReply(m)) continue;
			if (callMeta(m)) {
				const record = records.get(m.id);
				if (record && record.id !== incoming.ringing?.callId && record.id !== incoming.accepted?.callId) push({ key: m.id, at: record.endedAt, record });
				continue;
			}
			const tr = plugins.on("translate") ? translationOf(m) : null;
			const content = live?.kind === "regenerate" && live.targetId === m.id ? live.text : tr && !originals[m.id] ? tr.text : (session.display[m.id] ?? m.content);
			// 이미지 생성 플러그인으로 그린 사진 + 사용자가 첨부한 사진은 말풍선 뒤에 사진으로
			const attachments = Array.isArray((m.meta as { attachments?: unknown } | null)?.attachments)
				? ((m.meta as { attachments: string[] }).attachments).map((p) => ({ kind: "photo" as const, text: p }))
				: [];
			const photos = [
				...attachments,
				...(plugins.on("imagegen") ? generatedImagesOf(m).map((g) => ({ kind: "photo" as const, text: g.path })) : []),
			];
			const pending = (live?.kind === "regenerate" || live?.kind === "continue") && live.targetId === m.id;
			const msgAt = arrivedAt(m);
			if (m.role === "assistant" && multi) {
				const parts = speakers(content);
				parts.forEach((p, i) => {
					const lines = [...bubbles(p.text, htmlOn), ...(i === parts.length - 1 ? photos : [])];
					if (lines.length) push({ key: `${m.id}:${i}`, at: msgAt, mine: false, msg: m, lines, speaker: p.speaker, pending });
				});
				if (!parts.length && (photos.length || pending)) push({ key: m.id, at: msgAt, mine: false, msg: m, lines: photos, pending });
				continue;
			}
			const lines = [...bubbles(content, htmlOn), ...photos];
			if (!lines.length && !pending) continue;
			const theirs = foreign && m.role === "user";
			push({ key: m.id, at: msgAt, mine: m.role === "user" && !foreign, msg: m, lines, pending, speaker: theirs ? me?.name : undefined });
		}
		if (live?.kind === "peek") {
			const now = Date.now();
			const parts = parsePeek(live.text, me?.name ?? "", ch?.name ?? "");
			parts.forEach((p, i) => push({ key: `peek-${i}`, at: now, mine: p.mine, lines: bubbles(p.text, htmlOn), pending: true }));
			if (!parts.length) push({ key: "peek-wait", at: now, mine: false, lines: [], pending: true });
		}
		if (live?.kind === "send" && !live.voiceCall) {
			const now = Date.now();
			if (live.userText) push({ key: "live-user", at: now, mine: true, lines: bubbles(live.userText, htmlOn) });
			// 엔진이 생성을 시작해야 "입력 중" (답을 미루면 신호가 오지 않음)
			if (!live.started) return out;
			const parts = speakers(live.text).filter((p) => p.text);
			if (!parts.length) push({ key: "live-ai", at: now, mine: false, lines: [], pending: true });
			parts.forEach((p, i) => push({ key: `live-ai-${i}`, at: now, mine: false, lines: bubbles(p.text, htmlOn), speaker: p.speaker, pending: true }));
		}
		// 다른 창이 이 대화의 응답을 받는 중 (5-I-3). 일과가 있는 상대는 답이 늦게 오므로 보이지 않음
		if (otherWindowTyping && !lifeOn) push({ key: "remote-typing", at: Date.now(), mine: false, lines: [], pending: true });
		return out;
	});
	/** 상대가 아직 답하지 않은 내 마지막 메시지 → "1" */
	const unreadMine = $derived.by(() => {
		const last = rows.filter((r) => r.kind === "msg" && !r.pending).at(-1);
		if (!last?.mine) return null;
		// 1) 숨겨 둔 답(늦게 오는 답·읽씹)이 이미 읽혔으면 "1"이 사라진다
		const lastUser = session.messages.findLastIndex((m) => m.role === "user");
		const reply = session.messages.slice(lastUser + 1).find((m) => m.role === "assistant");
		const replyReadAt = reply ? lifeOf(reply).readAt : undefined;
		if (reply && (replyReadAt == null || replyReadAt <= now)) return null;
		// 2) 엔진 지연 답장: 마지막 사용자 메시지의 readAt이 지났으면 읽힘
		const userMsg = lastUser >= 0 ? session.messages[lastUser] : undefined;
		const userReadAt = userMsg ? lifeOf(userMsg).readAt : undefined;
		if (typeof userReadAt === "number" && userReadAt <= now) return null;
		return last.key;
	});
	const lastAi = $derived(session.messages.findLast((m) => m.role === "assistant" && !hiddenReply(m) && !callMeta(m)));

	// ---- 메뉴 ----
	let menu = $state<{ at: { x: number; y: number; align?: "start" | "end" }; items: MenuItem[]; footer?: MenuItem[]; sheet?: boolean } | null>(null);
	// 대화방 ≡ 메뉴 아래 줄 (5-J-6): 알림 끄기·즐겨찾기(대화 meta)·맨 위 고정(대화방 창)
	const roomWallpaper = $derived(roomMeta.phoneWallpaper ?? null);
	const roomWallBg = $derived(roomWallpaper ? wallpaperCss(roomWallpaper) : null);
	const roomWallAlpha = $derived(Math.min(1, Math.max(0, typeof roomMeta.phoneWallpaperOpacity === "number" ? roomMeta.phoneWallpaperOpacity : 0.25)));
	const roomWallScrimColor = $derived(roomMeta.phoneWallpaperScrimColor || null);
	let themeOpen = $state(false);
	function openRoomTheme() {
		if (windowed || embedded) {
			themeOpen = true;
		} else {
			panel.tab = "theme";
			if (!panel.open) panel.toggle();
		}
	}
	function roomFooter(): MenuItem[] {
		return [
			{ id: "mute", label: roomMeta.chatMuted ? $_("phoneUi.unmuteChat") : $_("phoneUi.muteChat"), icon: roomMeta.chatMuted ? BellOff : Bell, checked: !!roomMeta.chatMuted, onselect: () => void library.patchMeta(conv.id, { chatMuted: roomMeta.chatMuted ? null : true }) },
			{ id: "fav", label: roomMeta.chatFavorite ? $_("phoneUi.unfavoriteChat") : $_("phoneUi.favoriteChat"), icon: Star, checked: !!roomMeta.chatFavorite, onselect: () => void library.patchMeta(conv.id, { chatFavorite: roomMeta.chatFavorite ? null : true }) },
			// 설정(톱니)은 API 설정 하나로 (M48-2). 오른쪽 패널은 패널 아이콘
			{ id: "api", label: $_("phoneUi.messengerSettings"), icon: Settings, onselect: () => (apiDialog = true) },
			...(onopenpanel ? [{ id: "panel", label: panel.open ? $_("settings.chrome.closeRightPanel") : $_("settings.chrome.openRightPanel"), icon: PanelRight, checked: panel.open, onselect: onopenpanel }] : []),
			{ id: "window", label: $_("phoneUi.openWindow"), icon: AppWindow, visible: !windowed, onselect: () => void openChatWindow(conv.id, ch?.name ?? conv.title) },
			{ id: "pin", label: pinned ? $_("phoneUi.unpinWindow") : $_("phoneUi.pinWindow"), icon: Pin, checked: pinned, visible: windowed, onselect: () => void togglePin() },
		];
	}
	// + 메뉴로 옮긴 대필 (5-J-6)
	let ghostRef = $state<{ press: () => void } | null>(null);
	/** 번역이 있는 메시지 중 원문을 보기로 한 것 */
	let originals = $state<Record<string, boolean>>({});

	function startEdit(m: Message) {
		editingId = m.id;
		editDraft = m.content;
	}
	function cancelEdit() {
		editingId = null;
		editDraft = "";
	}
	async function saveEdit(m: Message) {
		const next = editDraft;
		editingId = null;
		if (next !== m.content) {
			await session.edit(m, next);
			phone.setPreview(conv.id, session.messages);
		}
	}
	async function showPrompt(m: Message) {
		const data = await session.sentPrompt(m).catch(() => null);
		promptView = { msg: m, data: data ?? null };
	}

	function bubbleMenu(e: MouseEvent, r: Row) {
		if (!r.msg || session.busy || editingId) return;
		if (window.getSelection()?.toString().trim()) return;
		e.preventDefault();
		const m = r.msg;
		const meta = metaOf(m);
		const isFolded = !!folded[m.id];
		menu = {
			at: { x: e.clientX, y: e.clientY },
			sheet: true,
			items: [
				{
					label: $_("phoneUi.copyMenu"),
					icon: Copy,
					onselect: () =>
						navigator.clipboard.writeText(m.content).then(
							() => toasts.show({ tone: "success", message: $_("phoneUi.copiedToast"), log: false }),
							() => toasts.error($_("phoneUi.copyFailedToast")),
						),
				},
				{ label: $_("storyTimeline.branch"), visible: !!hostConv, onselect: async () => {
					const fork = await library.branch(conv.id, m.id);
					openConversation(fork);
				} },
				{ label: $_("phoneUi.editMenu"), icon: Pencil, onselect: () => startEdit(m) },
				{ label: meta.hidden ? $_("msgItem.showToAi") : $_("msgItem.hideFromAi"), icon: meta.hidden ? Eye : EyeOff, onselect: () => session.setHidden(m, !meta.hidden) },
				{ label: isFolded ? $_("phoneUi.expand") : $_("phoneUi.collapse"), icon: isFolded ? ChevronsUpDown : ChevronsDownUp, onselect: () => (folded[m.id] = !isFolded) },
				{ label: $_("phoneUi.viewPromptMenu"), icon: FileSearch, separator: true, onselect: () => void showPrompt(m) },
				...(m.id === session.last?.id && m.role === "assistant" ? [{ label: $_("phoneUi.regenReplyMenu"), icon: RefreshCw, onselect: again }] : []),
				...(plugins.on("translate")
					? [
							translationOf(m)
								? { label: originals[m.id] ? $_("phoneUi.showTrans") : $_("phoneUi.showOrig"), icon: Languages, onselect: () => (originals[m.id] = !originals[m.id]) }
								: { label: $_("phoneUi.translateMenu"), icon: Languages, onselect: async () => session.update(await translateMessage(m)) },
						]
					: []),
				...(plugins.on("tts") ? [{ label: speech.messageId === m.id ? $_("phoneUi.stopSpeak") : $_("phoneUi.readAloud"), icon: Volume2, onselect: () => speak(m, translationOf(m)?.text ?? m.content) }] : []),
				...(plugins.on("imagegen") && m.role === "assistant"
					? [{ label: $_("phoneUi.drawPhotoMenu"), icon: ImagePlus, onselect: async () => (toasts.info($_("phoneUi.drawingToast")), session.update(await drawMessage(m))) }]
					: []),
				{
					label: $_("common.delete"),
					icon: Trash2,
					danger: true,
					separator: true,
					onselect: async () => {
						if (await confirmAction({ title: $_("phoneUi.deleteMsgTitle"), message: $_("phoneUi.deleteMsgBody"), confirmLabel: $_("common.delete"), danger: true })) {
							await session.remove(m);
							phone.setPreview(conv.id, session.messages);
						}
					},
				},
			],
		};
	}
	function tapBubble(e: MouseEvent, r: Row) {
		if (capturing || !layout.mobile) return;
		const target = e.target as Element;
		if (target.closest("button, a, input, textarea, [contenteditable]")) return;
		if (!target.closest(".b, .photo, .sc-phone-sticker, .sticker-missing, .sc-phone-transfer, .html-card")) return;
		bubbleMenu(e, r);
	}
	let memories = $state(false);
	let proposals = $state<Awaited<ReturnType<typeof commands.listMemoryGraphProposals>>>([]);
	async function refreshMemories() {
		proposals = await call(commands.listMemoryGraphProposals(conv.id), { source: "memory_graph" });
	}
	let route = $state<{ active: boolean } | null>(null);
	async function routeStatus(room: string, active: boolean | null) {
		const value = await call(commands.timelinePhone(room, active), { source: "phone" });
		if (room === conv.id) route = value as typeof route;
		if (active !== null) await library.refresh(room);
	}
	$effect(() => {
		route = null;
		if (conv.hostConversationId) void routeStatus(conv.id, null);
	});
	/** 먼저 연락 스위치 (꺼짐 기본). 헤더의 종 아이콘으로 켜고 끈다 */
	const proactive = $derived.by(() => {
		if (!phoneOptions.proactive || group || !ch || (ch.kind !== "character" && ch.kind !== "cast")) return null;
		const { kind, id } = ch;
		const host = conv.hostConversationId;
		if (host) {
			const checked = chatPhone.proactive(host, kind, id);
			return { checked, toggle: async () => { await chatPhone.setProactive(host, kind, id, !checked); await routeStatus(conv.id, null); } };
		}
		const contact = phone.contacts.find((c) => c.contactKind === kind && c.contactId === id);
		if (kind !== "character" || phone.prefs.owner?.kind !== "persona" || !contact) return null;
		const checked = contact.proactive;
		return { checked, toggle: () => phone.setProactive({ kind, id }, !checked) };
	});
	/** 대화 전환: 폰에서 만나 일반 대화로 넘어간다 (최근 폰 대화가 함께 넘어감) */
	async function switchScene() {
		if (hostConv && await changeScene(conv, hostConv)) session.dismissSceneOffer();
	}

	// ---- 방 안 찾기 ----
	let searching = $state(false);
	let query = $state("");
	let hitAt = $state(0);
	let searchInput = $state<HTMLInputElement | null>(null);
	const hits = $derived.by(() => {
		const q = query.trim().toLowerCase();
		if (!q) return [] as string[];
		return session.messages.filter((m) => !hiddenReply(m) && m.content.toLowerCase().includes(q)).map((m) => m.id);
	});
	function openSearch() {
		searching = !searching;
		if (searching) void tick().then(() => searchInput?.focus());
		else query = "";
	}
	/** 최근 것부터 차례로 (Enter = 다음, Shift+Enter = 이전) */
	function showHit(step: number) {
		const n = hits.length;
		if (!n) return;
		hitAt = hitAt < 0 ? (step > 0 ? 0 : n - 1) : (hitAt + step + n) % n;
		const id = hits[n - 1 - hitAt];
		void jumpTo(id, { messageId: id, text: query.trim() } as ChatBookmark);
	}
	$effect(() => {
		void hits;
		hitAt = -1;
	});
	function roomMenu(e: MouseEvent) {
		const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
		menu = {
			at: { x: r.right, y: r.bottom + 4, align: "end" },
			items: [
				{ label: route?.active ? $_("storyTimeline.pause") : $_("storyTimeline.receive"), visible: !!conv.hostConversationId && !!proactive?.checked && route !== null, onselect: () => routeStatus(conv.id, !route?.active) },
				{ label: $_("storyTimeline.memories"), visible: plugins.on("memory") && pluginSetting.value?.memory?.mode === "advanced" && !watching, onselect: async () => { await refreshMemories(); memories = true; } },
				{ label: $_("sceneSwitch.menu"), icon: ArrowRightLeft, visible: !!hostConv, disabled: session.busy, onselect: switchScene },
				{ label: $_("phoneUi.groupInviteMenu"), icon: UserPlus, visible: !!roomMembers, onselect: () => void openGroupEdit() },
				{ label: $_("phoneUi.peekMenu"), icon: Eye, visible: !group, disabled: session.busy, onselect: peek },
				{ label: $_("phoneUi.regenLastMenu"), icon: RefreshCw, disabled: session.busy || !lastAi || session.last?.id !== lastAi.id, onselect: again },
				{ label: $_("phoneUi.roomThemeMenu"), icon: Palette, separator: true, onselect: openRoomTheme },
				{ label: $_("phoneUi.captureMenu"), icon: Scissors, onselect: startCapture },
				{ label: $_("phoneUi.leaveRoomMenu"), icon: LogOut, separator: true, visible: !!group && !watching && group.length >= 2, onselect: () => void leaveRoom(library.conversation(conv.id) ?? conv) },
				{
					label: $_("phoneUi.deleteRoomMenu"),
					icon: Trash2,
					danger: true,
					onselect: async () => {
						if (await deleteRoom(library.conversation(conv.id) ?? conv)) onback();
					},
				},
				{
					separator: true,
					label: $_("phoneUi.moveToChatTab"),
					icon: ExternalLink,
					onselect: async () => {
						const copy = await call(commands.copyConversationAsChat(conv.id), { source: "phone" });
						await library.load();
						nav.go({ page: "character", charId: copy.characterId ?? undefined, convId: copy.id });
					},
				},
			],
			footer: roomFooter(),
		};
	}
</script>

{#if memories}
	<MemoryBoard conversationId={conv.id} {proposals} onchanged={refreshMemories} onclose={() => (memories = false)}
		onopen={(cid, mid) => {
			if (cid === conv.id) void jumpTo(mid);
			else {
				const target = library.conversation(cid);
				if (target) openConversation(target);
			}
		}} />
{/if}

{#if inCall && ch}
	<PhoneCall {session} {incomingId} name={ch.name} avatar={fileSrc(ch.avatar)} onend={() => { inCall = false; incomingId = undefined; void done(); void scrollDown(); }} />
{:else if transcript}
	<CallTranscript record={transcript} name={ch?.name ?? $_("phoneUi.unknownContact")} me={me?.name ?? $_("phoneUi.meFallback")} onback={closeTranscript} />
{:else if profileTarget}
	<PhoneProfile target={profileTarget} convId={conv.id} onback={() => (profileTarget = null)} />
{:else}
<div
	class="room sc-phone-room"
	class:has-wall={!!roomWallBg}
	style:--room-wall-bg={roomWallBg ?? undefined}
	style:--room-wall-alpha={roomWallBg ? String(roomWallAlpha) : undefined}
	style:--room-wall-scrim={roomWallBg && roomWallScrimColor ? roomWallScrimColor : undefined}
>
	<div class="room-bar sc-phone-room-bar">
		<div class="room-title-wrap">
			{#if !windowed || embedded}<button class="plain" aria-label={$_("phoneUi.backAria")} onclick={onback}><ChevronLeft /></button>{/if}
			<span class="room-title"><span class="title-row"><strong>{ch?.name ?? (orphan ? $_("phoneUi.unknownContact") : conv.title)}</strong>{#if group}<button class="group-count" title={$_("phoneUi.groupInviteMenu")} aria-label={$_("phoneUi.groupChatAria", { values: { count: memberLooks.length + (watching ? 0 : 1) } })} onclick={() => void openGroupEdit()}><Users />{memberLooks.length + (watching ? 0 : 1)}</button>{/if}{#if hostConv && !embedded}<button class="host-link" title={$_("phoneUi.goToHostChat")} onclick={goToHost}><ExternalLink />{hostConv.title}</button>{/if}</span><ScheduleDot characterId={partnerKey} /></span>
		</div>
		<span class="bar-btns">
			{#if !capturing}
				<button class="plain" class:on={searching} aria-label={$_("phoneUi.searchAria")} title={$_("phoneUi.searchAria")} aria-pressed={searching} onclick={openSearch}><Search /></button>
			{/if}
			{#if proactive && !capturing && !foreign}
				<button class="plain" class:on={proactive.checked} aria-label={$_("phoneSchedule.proactive")} title={$_("phoneSchedule.proactive")} aria-pressed={proactive.checked} onclick={() => void proactive?.toggle()}>{#if proactive.checked}<Bell />{:else}<BellOff />{/if}</button>
			{/if}
			{#if ch && !group && !capturing && !foreign}
				<button class="plain" disabled={!!incoming.ringing || session.busy || session.loading || slashRuns.isRunning(conv.id)} aria-label={$_("phoneCall.title")} title={$_("phoneCall.title")} onclick={() => (inCall = true)}><Phone /></button>
			{/if}
			<button class="plain" aria-label={$_("phoneUi.roomMenuAria")} onclick={roomMenu}><Menu /></button>
		</span>
	</div>
	{#if searching}
		<div class="room-search" role="search">
			<input bind:this={searchInput} bind:value={query} placeholder={$_("phoneUi.searchPlaceholder")} aria-label={$_("phoneUi.searchAria")}
				onkeydown={(e) => {
					if (e.key === "Enter") { e.preventDefault(); showHit(e.shiftKey ? -1 : 1); }
					else if (e.key === "Escape") openSearch();
				}} />
			<span class="count">{query.trim() ? `${hitAt < 0 ? 0 : hitAt + 1}/${hits.length}` : ""}</span>
			<button class="plain" aria-label={$_("phoneUi.searchPrev")} disabled={!hits.length} onclick={() => showHit(-1)}><ChevronUp /></button>
			<button class="plain" aria-label={$_("phoneUi.searchNext")} disabled={!hits.length} onclick={() => showHit(1)}><ChevronDown /></button>
			<button class="plain" aria-label={$_("phoneUi.searchClose")} onclick={openSearch}><X /></button>
		</div>
	{/if}

	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="msgs sc-phone-msgs" class:capture-mode={capturing} class:shooting class:anon={shooting && anon} bind:this={scroller} onclickcapture={pickFrom}>
		{#if session.loading}
			<p class="hint">{$_("phoneUi.loading")}</p>
		{:else if !rows.length}
			<p class="hint">{$_("phoneUi.emptyRoomHint", { values: { name: ch?.name ?? $_("phoneUi.partnerFallback") } })}{#if characterPhone}<br />{$_("phoneUi.emptyRoomPeekHint")}{/if}</p>
		{/if}
		{#each rows as r (r.key)}
			{#if r.kind === "date"}
				<div class="date">{r.date}</div>
			{:else if r.record}
				{@const record = r.record}
				{@const mine = record.caller === "user"}
				<div class="sc-bubble-group" class:me={mine} class:them={!mine} class:sc-bubble-me={mine} class:sc-bubble-them={!mine}>
					{#if !mine}<Avatar name={ch?.name ?? conv.title} src={fileSrc(ch?.avatar)} size={36} />{/if}
					<div class:stack={!mine}>
						{#if !mine}<span class="name sc-bubble-name">{ch?.name ?? conv.title}</span>{/if}
						<div class="line">
							{#if mine}<span class="t">{r.time}</span>{/if}
							<button class="b sc-bubble call-entry" disabled={capturing} title={mine ? $_("phoneCall.outgoing") : $_("phoneCall.incoming")} oncontextmenu={(event) => {
								if (!hostConv) return;
								event.preventDefault();
								const messageId = r.key;
								menu = { at: { x: event.clientX, y: event.clientY }, items: [
									{ label: $_("storyTimeline.branchCall"), onselect: async () => openConversation(await library.branch(conv.id, messageId)) },
								] };
							}} onclick={() => { historyScroll = scroller?.scrollTop ?? 0; transcript = record; }}>
								{#if mine}<PhoneOutgoing size={16} />{:else}<PhoneIncoming size={16} />{/if}
								{#if record.missed}{$_("phoneCall.missed")}{:else}{$_("phoneCall.ended")} · {callDuration(Math.max(0, Math.floor((record.endedAt - record.startedAt) / 1000)))}{/if}
							</button>
							{#if !mine}<span class="t">{r.time}</span>{/if}
						</div>
					</div>
				</div>
			{:else if r.mine}
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
				<div id={r.msg ? `msg-${r.msg.id}` : undefined} class="me sc-bubble-group sc-bubble-me" class:cont={r.cont} role="group" onclick={(e) => tapBubble(e, r)} oncontextmenu={(e) => bubbleMenu(e, r)}>
					{#if r.msg && editingId === r.msg.id}
						<div class="inline-edit bubble-edit">
							<Textarea
								bind:value={editDraft}
								autosize
								maxRows={10}
								aria-label={$_("phoneUi.editMsgAria")}
								onkeydown={(e) => {
									if (e.key === "Escape") cancelEdit();
									if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && r.msg) void saveEdit(r.msg);
								}}
							/>
							<div class="inline-edit-btns">
								<Button size="sm" variant="ghost" onclick={cancelEdit}>{$_("common.cancel")}</Button>
								<Button size="sm" variant="primary" onclick={() => r.msg && saveEdit(r.msg)}>{$_("common.save")}</Button>
							</div>
						</div>
					{:else if r.msg && folded[r.msg.id]}
						<div class="line" {...captureAttrs(r)}>
							<span class="t">{r.pending ? "" : r.time}</span>
							<button type="button" class="b folded-b" onclick={() => r.msg && (folded[r.msg.id] = false)}>{$_("phoneUi.foldedMsg")}</button>
						</div>
					{:else}
						{#each r.lines ?? [] as l, i (i)}
							<div class="line" {...captureAttrs(r, i)}>
								{#if i === (r.lines?.length ?? 0) - 1}
									<span class="t">{#if unreadMine === r.key}<span class="read">1</span>{/if}{r.pending ? "" : r.time}</span>
								{/if}
								{#if l.kind === "photo"}
									<img class="photo" src={fileSrc(l.text)} alt={$_("phoneUi.attachedPhotoAlt")} loading="lazy" />
								{:else if l.kind === "transfer" || l.kind === "sticker" || l.kind === "invite"}
									<PhoneSpecialBubble line={l} msg={r.msg} mine />
								{:else if l.kind === "html" && l.scripts === false}
									<div class="b sc-bubble rich">{@html renderBubble(htmlWithBreaks(l.text))}</div>
								{:else if l.kind === "html"}
									<div class="html-card"><HtmlView code={l.text} scripts={l.scripts ?? true} /></div>
								{:else}
									<div class="b sc-bubble">{#if l.rich}{@html renderBubble(l.text)}{:else}{l.text}{/if}</div>
								{/if}
							</div>
						{/each}
						<!-- 말풍선 아래 칩 (5-M-1, 디스코드처럼): 상대의 이모지 반응, 몰래 보낸 표시 -->
						{#if reactionOf(r.msg) || (r.msg?.meta as { silent?: boolean } | null | undefined)?.silent}
							<div class="chips">
								{#if reactionOf(r.msg)}<span class="chip react sc-phone-reaction" aria-label={$_("phoneSchedule.reactionAria", { values: { emoji: reactionOf(r.msg) } })}><span class="emo">{reactionOf(r.msg)}</span><span class="n">1</span></span>{/if}
								{#if (r.msg?.meta as { silent?: boolean } | null | undefined)?.silent}<span class="chip silent sc-phone-silent-chip" title={$_("phoneUi.silentMark")}><EyeOff aria-hidden="true" />{$_("phoneUi.silentChip")}</span>{/if}
							</div>
						{/if}
					{/if}
				</div>
			{:else}
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
				<div id={r.msg ? `msg-${r.msg.id}` : undefined} class="them sc-bubble-group sc-bubble-them" class:cont={r.cont} role="group" onclick={(e) => tapBubble(e, r)} oncontextmenu={(e) => bubbleMenu(e, r)}>
					{#if !r.cont}{@const who = speakerLook(r.speaker)}<button type="button" class="av-btn" title={$_("phoneUi.viewProfileTitle", { values: { name: who.name } })} onclick={() => openProfilePage(r.speaker)}><Avatar name={who.name} src={fileSrc(who.avatar)} fit={who.avatarFit} color={who.color} size={36} /></button>{:else}<span class="pad"></span>{/if}
					<div class="stack">
						{#if !r.cont}<span class="name sc-bubble-name">{speakerLook(r.speaker).name}</span>{/if}
						{#if r.msg && editingId === r.msg.id}
							<div class="inline-edit bubble-edit">
								<Textarea
									bind:value={editDraft}
									autosize
									maxRows={10}
									aria-label={$_("phoneUi.editMsgAria")}
									onkeydown={(e) => {
										if (e.key === "Escape") cancelEdit();
										if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && r.msg) void saveEdit(r.msg);
									}}
								/>
								<div class="inline-edit-btns">
									<Button size="sm" variant="ghost" onclick={cancelEdit}>{$_("common.cancel")}</Button>
									<Button size="sm" variant="primary" onclick={() => r.msg && saveEdit(r.msg)}>{$_("common.save")}</Button>
								</div>
							</div>
						{:else if r.msg && metaOf(r.msg).hidden}
							<div class="line" {...captureAttrs(r)}>
								<button type="button" class="b folded-b" onclick={() => r.msg && (hidden[r.msg.id] = !hidden[r.msg.id])}>{$_("phoneUi.hiddenMsg")}</button>
								{#if !r.pending}<span class="t">{r.time}</span>{/if}
							</div>
							
							{#if !!hidden[r.msg.id]}
								{#each r.lines ?? [] as l, i (i)}
									<div class="line" {...captureAttrs(r, i)}>
										{#if l.kind === "image" && lookupCg(images, l.text)}
											<img class="photo" src={lookupCg(images, l.text)} alt={l.text} loading="lazy" />
										{:else if l.kind === "photo"}
											<img class="photo" src={fileSrc(l.text)} alt={$_("phoneUi.drawnPhotoAlt")} loading="lazy" />
										{:else if l.kind === "html" && plugins.on("status") && isStatusPin({ kind: "html", code: l.text })}
											<!-- 폰에서는 이 말풍선의 상태창을 직접 연다 -->
											<button type="button" class="b pin-ref sc-status-pin-ref" onclick={() => (statusPreview = l)}>{$_("phoneUi.statusWindowBtn")}</button>
										{:else if l.kind === "html" && l.scripts === false}
											<!-- 코드 블록 밖 HTML (HTML 플러그인): 틀 없이 말풍선 안에 -->
											<div class="b sc-bubble rich">{@html renderBubble(htmlWithBreaks(l.text))}</div>
										{:else if l.kind === "html"}
											<div class="html-card"><HtmlView code={l.text} scripts={l.scripts ?? true} /></div>
										{:else if l.kind === "transfer" || l.kind === "sticker" || l.kind === "invite"}
											<PhoneSpecialBubble line={l} msg={r.msg} mine={false} onchange={() => void session.load({ quiet: true })} />
										{:else}
											<div class="b sc-bubble">{#if l.rich}{@html renderBubble(l.text)}{:else}{l.kind === "image" ? $_("phoneUi.photoFallback", { values: { key: l.text } }) : l.text}{/if}</div>
										{/if}
										{#if i === (r.lines?.length ?? 0) - 1 && !r.pending}<span class="t">{r.time}</span>{/if}
									</div>
								{/each}
							{/if}
						{:else if r.msg && folded[r.msg.id]}
							<div class="line" {...captureAttrs(r)}>
								<button type="button" class="b folded-b" onclick={() => r.msg && (folded[r.msg.id] = false)}>{$_("phoneUi.foldedMsg")}</button>
								{#if !r.pending}<span class="t">{r.time}</span>{/if}
							</div>
						{:else}
							{#each r.lines ?? [] as l, i (i)}
								<div class="line" {...captureAttrs(r, i)}>
									{#if l.kind === "image" && lookupCg(images, l.text)}
										<img class="photo" src={lookupCg(images, l.text)} alt={l.text} loading="lazy" />
									{:else if l.kind === "photo"}
										<img class="photo" src={fileSrc(l.text)} alt={$_("phoneUi.drawnPhotoAlt")} loading="lazy" />
									{:else if l.kind === "html" && plugins.on("status") && isStatusPin({ kind: "html", code: l.text })}
										<!-- 폰에서는 이 말풍선의 상태창을 직접 연다 -->
										<button type="button" class="b pin-ref sc-status-pin-ref" onclick={() => (statusPreview = l)}>{$_("phoneUi.statusWindowBtn")}</button>
									{:else if l.kind === "html" && l.scripts === false}
										<!-- 코드 블록 밖 HTML (HTML 플러그인): 틀 없이 말풍선 안에 -->
										<div class="b sc-bubble rich">{@html renderBubble(htmlWithBreaks(l.text))}</div>
									{:else if l.kind === "html"}
										<div class="html-card"><HtmlView code={l.text} scripts={l.scripts ?? true} /></div>
									{:else if l.kind === "transfer" || l.kind === "sticker" || l.kind === "invite"}
										<PhoneSpecialBubble line={l} msg={r.msg} mine={false} onchange={() => void session.load({ quiet: true })} />
									{:else}
										<div class="b sc-bubble">{#if l.rich}{@html renderBubble(l.text)}{:else}{l.kind === "image" ? $_("phoneUi.photoFallback", { values: { key: l.text } }) : l.text}{/if}</div>
									{/if}
									{#if i === (r.lines?.length ?? 0) - 1 && !r.pending}<span class="t">{r.time}</span>{/if}
								</div>
							{/each}
							{#if r.pending && !(r.lines?.length)}
								<div class="line"><div class="b typing"><TypingIndicator name={ch?.name ?? ""} /></div></div>
							{/if}
						{/if}
					</div>
				</div>
			{/if}
		{/each}
	</div>

	{#if pendingImages.length}
		<div class="attach-strip">
			{#each pendingImages as p, i (p + i)}
				<span class="attach-item">
					<img src={fileSrc(p)} alt={$_("phoneUi.attachedImgAlt")} />
					<button type="button" aria-label={$_("phoneUi.removeAttachAria")} onclick={() => removePendingImage(i)}><X /></button>
				</span>
			{/each}
		</div>
	{/if}
	{#if hostConv && !capturing && !watching && !group}
		<SceneSuggestion {conv} {session} />
	{/if}
	{#if silent}
		<div class="imp-banner silent-banner">
			<span><EyeOff /> {$_("phoneUi.silentBanner")}</span>
			<button type="button" onclick={() => (sendMode = "normal")}>{$_("phoneUi.silentOff")}</button>
		</div>
	{:else if impersonating}
		<div class="imp-banner">
			<span><UserRoundPen /> <b>{ch?.name ?? $_("phoneUi.partnerFallback")}</b> {$_("phoneUi.impersonateBanner")}</span>
			<button type="button" onclick={() => (sendMode = "normal")}>{$_("common.cancel")}</button>
		</div>
	{/if}
	{#if orphan || foreign}
		<p class="orphan-note" role="note">{orphan ? $_("phoneUi.orphanReadOnly") : $_("phoneUi.otherPersonaReadOnly", { values: { name: me?.name ?? "" } })}</p>
	{:else}
	{#if watching && !capturing}
		<div class="watch-bar">
			<span>{$_("phoneUi.watchBanner")}</span>
			{#if session.busy}
				<button type="button" class="send on" aria-label={$_("phoneUi.stopAria")} onclick={() => session.cancel()}><Square /></button>
			{:else}
				<button type="button" class="watch-go" onclick={() => void nudge()}>{$_("phoneUi.watchContinue")}</button>
			{/if}
		</div>
	{/if}
	<form
		hidden={capturing || watching}
		class="input sc-phone-input"
		onsubmit={(e) => {
			e.preventDefault();
			void send();
		}}
	>
		<button type="button" class="plus-btn" class:on={trayOpen} aria-label={$_("phoneUi.plusMenuAria")} aria-expanded={trayOpen} onclick={() => (tray = trayOpen ? "closed" : "plus")}><Plus /></button>
		{#if plugins.on("ghostwrite")}
			<Ghostwrite bind:this={ghostRef} headless convId={session.convId} getDraft={() => draft} setDraft={(v) => (draft = v)} disabled={session.busy} />
		{/if}
		<textarea bind:value={draft} rows="1" readonly={ghost.isRunning(session.convId)} placeholder={impersonating ? $_("phoneUi.impersonatePlaceholder", { values: { name: ch?.name ?? $_("phoneUi.partnerFallback") } }) : characterPhone ? $_("phoneUi.sendAsPlaceholder", { values: { name: me?.name ?? $_("phoneUi.meFallback") } }) : $_("phoneUi.inputPlaceholder")} aria-label={$_("phoneUi.inputAria")} {onkeydown} onfocus={() => silentSend.register(sendSilentlyOnceRef)}></textarea>
		{#if session.busy || scriptRunning}
			<!-- 스크립트가 돌면 스크립트째 멈춤 (5-E-20-6-8), 아니면 응답만 -->
			<button type="button" class="send on" aria-label={scriptRunning ? $_("phoneUi.stopScriptAria") : $_("phoneUi.stopAria")} onclick={() => (scriptRunning ? slashRuns.stop(session.convId, session) : session.cancel())}><Square /></button>
		{:else}
			{@const empty = !draft.trim() && !pendingImages.length}
			<!-- 빈 입력으로 누르면 답장 더 받기 (내 메시지 없이) -->
			<button type={empty ? "button" : "submit"} class="send" class:on={!empty} aria-label={empty ? $_("phoneUi.nudgeMenu") : $_("phoneUi.sendAria")} title={empty ? $_("phoneUi.nudgeMenu") : undefined} disabled={session.loading || (empty && impersonating)} onclick={() => { if (empty) void nudge(); }}><Send /></button>
		{/if}
	</form>
	{/if}
	{#if capturing}
		<PhoneCaptureBar
			{pickedCount}
			{shooting}
			bind:anon
			oncancel={endCapture}
			ontogallery={captureToGallery}
			ondownload={captureDownload}
			oncopy={captureCopy}
		/>
	{/if}
	{#if trayOpen}
		<div class="tray-pane">
			{#if stickerOpen}
				<StickerPicker packs={roomMeta.phoneStickerPacks ?? null} onpick={(k) => void sendSticker(k)} />
			{:else if qrOpen}
				<div class="tray-qr sc-phone-quick-reply">
					<QuickReplyList {session} conv={library.conversation(conv.id) ?? conv} getDraft={() => draft} setDraft={(v) => (draft = v)} enabledOnly onran={() => (tray = "closed")} />
				</div>
			{:else if plusOpen}
				<PhonePlusTray
					convId={session.convId}
					busy={session.busy || session.loading}
					ongift={ch && !group ? () => (gifting = true) : undefined}
					{impersonating}
					{silent}
					{draft}
					onpickimages={pickImages}
					ontoggleimpersonate={() => (sendMode = impersonating ? "normal" : "impersonating")}
					onopensticker={() => (tray = "sticker")}
					onopentransfer={() => (transferOpen = true)}
					ontogglesilent={() => (sendMode = silent ? "normal" : "silent")}
					onopenqr={() => (tray = "qr")}
					onghostpress={() => ghostRef?.press()}
					onghostundo={() => ghost.undo(session.convId, (v) => (draft = v))}
					onpeek={() => void peek()}
					onclose={() => (tray = "closed")}
				/>
			{/if}
		</div>
	{/if}
</div>
{/if}

{#if gifting && ch}
	<CharacterStickers {session} name={ch.name} sender={me ? { name: me.name, kind: me.kind, id: me.id } : null} onclose={() => { gifting = false; phone.setPreview(conv.id, session.messages); }} />
{/if}

{#if statusPreview}
	<Dialog open onclose={() => (statusPreview = null)} title={$_("phoneUi.statusWindowBtn")} size="md">
		<StatusWindow blocks={[{ kind: "html", code: statusPreview.text, scripts: statusPreview.scripts }]} bare />
	</Dialog>
{/if}
<PhoneTransferDialog bind:open={transferOpen} onsend={(amount, memo) => void sendTransfer(amount, memo)} />

{#if menu}
	<ContextMenu at={menu.at} items={menu.items} footer={menu.footer} sheet={menu.sheet} label={$_("finalPolish.phoneMsgMenuAria")} onclose={() => (menu = null)} />
{/if}

<SelectionMenu {scroller} conv={library.conversation(conv.id) ?? conv} {session} characterName={ch?.name} disabled={!!editingId} oncard={(c) => (card = c)} />
<TextCardDialog {card} charId={conv.characterId ?? undefined} convId={conv.id} onclose={() => (card = null)} />

<SentPromptDialog
	prompt={promptView}
	messageIndex={promptView ? session.messages.indexOf(promptView.msg) : 0}
	onclose={() => (promptView = null)}
/>

{#if windowed || embedded}
	<Dialog bind:open={themeOpen} title={$_("phoneUi.roomThemeMenu")} size="md">
		<ThemePanel {conv} inDialog />
	</Dialog>
{/if}

{#if groupEdit && roomMembers}
	<PhoneGroupDialog editing candidates={groupEdit} me={me} initial={roomMembers} initialWithOwner={!watching} onsave={(_t, members, withOwner) => setGroupMembers(conv.id, members, withOwner)} onclose={() => (groupEdit = null)} />
{/if}
{#if apiDialog}
	<PhoneApiDialog owner={ownerWho && me ? { key: `${ownerWho.kind}:${ownerWho.id}`, name: me.name } : null} onclose={() => (apiDialog = false)} />
{/if}

<style>
	/* 나를 뺀 단체 채팅방 (M69): 입력칸 대신 */
	.watch-bar {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 12px;
		border-top: 1px solid var(--border);
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: 12px;
	}
	.watch-bar span {
		flex: 1;
		min-width: 0;
	}
	.watch-go {
		flex: none;
		padding: 6px 12px;
		border: none;
		border-radius: 999px;
		background: var(--accent);
		color: var(--accent-contrast, #fff);
		font: inherit;
		font-size: 13px;
		cursor: pointer;
	}
	/* 단체 채팅방 인원 (M68) — 누르면 초대·내보내기 */
	.group-count {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		flex: none;
		padding: 0 4px;
		border: none;
		background: none;
		color: var(--text-muted);
		font: inherit;
		font-size: 12px;
		cursor: pointer;
	}
	/* .room-bar svg(22px)보다 앞서도록 .room-title까지 */
	.room-title .group-count :global(svg) {
		flex: none;
		width: 13px;
		height: 13px;
	}
	.host-link {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		flex: none;
		max-width: 160px;
		padding: 1px 7px;
		border: none;
		border-radius: 999px;
		background: color-mix(in oklab, var(--accent) 14%, transparent);
		color: var(--accent);
		font: inherit;
		font-size: 11px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		cursor: pointer;
		vertical-align: middle;
	}
	.room-title .host-link :global(svg) {
		flex: none;
		width: 11px;
		height: 11px;
	}
	.call-entry {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		font-variant-numeric: tabular-nums;
		cursor: pointer;
	}
	.call-entry:hover { filter: brightness(.95); }
	.room {
		position: relative;
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
		background: color-mix(in oklab, var(--accent) 8%, var(--bg));
		color: var(--text);
	}
	.room.has-wall {
		isolation: isolate;
		background: var(--room-wall-bg);
	}
	.room.has-wall::before {
		content: "";
		position: absolute;
		inset: 0;
		z-index: -1;
		pointer-events: none;
		background: var(--phone-room-scrim-color-preview, var(--room-wall-scrim, var(--bg-solid, var(--bg))));
		opacity: var(--phone-room-scrim-alpha-preview, var(--room-wall-alpha, 0.25));
	}
	.room.has-wall .room-bar {
		background: color-mix(in oklab, var(--surface-solid, var(--surface)) 76%, transparent);
		backdrop-filter: blur(10px);
	}
	.room.has-wall .date {
		background: color-mix(in oklab, var(--surface-solid, var(--surface)) 78%, transparent);
		color: var(--text);
	}
	.room.has-wall .name,
	.room.has-wall .t,
	.room.has-wall .hint {
		color: var(--text);
		text-shadow: 0 1px 2px color-mix(in oklab, var(--bg-solid, var(--bg)) 65%, transparent);
	}
	.room.has-wall .input {
		background: color-mix(in oklab, var(--surface-solid, var(--surface)) 86%, transparent);
		backdrop-filter: blur(10px);
	}
	.room-bar {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		padding: 6px 14px 10px;
		border-bottom: 1px solid color-mix(in oklab, var(--border) 60%, transparent);
	}
	.room-title-wrap {
		flex: 1;
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
	}
	.room-bar strong {
		flex: 1;
		font-size: 16px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.room-bar :global(svg.group) {
		width: 15px;
		height: 15px;
		margin-left: 6px;
		vertical-align: -2px;
		color: var(--text-faint);
	}
	.room-bar :global(svg) {
		width: 22px;
		height: 22px;
	}
	.bar-btns {
		display: flex;
		align-items: center;
		gap: 4px;
		flex: none;
	}
	.bar-btns .plain {
		width: 30px;
		height: 30px;
		border-radius: 8px;
		color: var(--text-muted);
	}
	.bar-btns .plain:hover,
	.bar-btns .plain.on {
		background: color-mix(in oklab, var(--text) 8%, transparent);
		color: var(--text);
	}
	.bar-btns .plain:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.room-bar .bar-btns :global(svg) {
		width: 18px;
		height: 18px;
	}
	.room-search {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 6px 12px;
		border-bottom: 1px solid color-mix(in oklab, var(--border) 60%, transparent);
	}
	.room-search input {
		flex: 1;
		min-width: 0;
		padding: 5px 10px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface);
		color: var(--text);
		font: inherit;
		font-size: 13px;
	}
	.room-search .count {
		min-width: 36px;
		text-align: center;
		color: var(--text-faint);
		font-size: 12px;
		font-variant-numeric: tabular-nums;
	}
	.room-search .plain {
		width: 26px;
		height: 26px;
		color: var(--text-muted);
	}
	.room-search .plain:disabled {
		opacity: 0.4;
	}
	.room-search :global(svg) {
		width: 16px;
		height: 16px;
	}
	.plain {
		display: grid;
		place-items: center;
		border: none;
		background: none;
		color: inherit;
		padding: 0;
		cursor: pointer;
	}
	.msgs {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: 10px;
		padding: 6px 12px 12px;
		overflow: auto;
	}
	.hint {
		align-self: center;
		margin-top: 40%;
		color: var(--text-muted);
		font-size: 13px;
	}
	.date {
		align-self: center;
		padding: 3px 12px;
		border-radius: 12px;
		background: color-mix(in oklab, var(--text) 14%, transparent);
		color: var(--text-muted);
		font-size: 11px;
	}
	.them {
		display: flex;
		gap: 8px;
		align-items: flex-start;
	}
	.them.cont,
	.me.cont {
		margin-top: -6px;
	}
	.them :global(.avatar) {
		flex-shrink: 0;
		overflow: hidden;
	}

	.pad {
		width: 36px;
		flex-shrink: 0;
	}
	.stack {
		display: flex;
		flex-direction: column;
		gap: 4px;
		max-width: 78%;
		min-width: 0;
		width: 100%;
	}
	.name {
		font-size: 12px;
		color: var(--text-muted);
	}
	.line {
		display: flex;
		align-items: flex-end;
		gap: 5px;
	}
	.me {
		align-self: flex-end;
		max-width: 78%;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 4px;
	}
	.b {
		padding: 7px 10px;
		border-radius: 14px;
		background: var(--bubble-ai);
		color: var(--bubble-ai-text);
		border: 1px solid color-mix(in oklab, var(--border) 65%, transparent);
		font-size: 14px;
		line-height: 1.4;
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.me .b {
		background: var(--bubble-user);
		color: var(--bubble-user-text);
		border-color: transparent;
	}
	.photo {
		display: block;
		max-width: 200px;
		border-radius: 14px;
	}
	.t {
		flex: none;
		font-size: 10px;
		color: var(--text-faint);
		display: flex;
		flex-direction: column;
		align-items: flex-end;
	}
	.read {
		color: var(--accent);
		font-weight: 700;
	}
	.typing {
		padding: 11px 12px;
		--typing-color: var(--text-faint);
	}
	/* 접은 상태창 (5-F-4-2) */
	.pin-ref {
		border: 1px dashed var(--border-strong);
		background: var(--surface);
		color: var(--text-muted);
		font-size: 12px;
		cursor: pointer;
	}
	.tray-pane {
		flex: none;
		height: var(--phone-tray-height, 268px);
		display: flex;
		flex-direction: column;
		overflow: hidden;
		background: var(--surface-2);
		border-top: 1px solid var(--border);
	}
	.tray-qr {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: 12px 14px 20px;
	}
	.input {
		display: flex;
		align-items: flex-end;
		gap: 8px;
		padding: 8px 12px 26px;
		background: var(--surface);
	}
	.input textarea {
		flex: 1;
		min-height: 36px;
		max-height: 96px;
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: 18px;
		background: var(--bg-sunken);
		outline: none;
		color: var(--text);
		font: inherit;
		font-size: 14px;
		resize: none;
		field-sizing: content;
	}
	.input textarea:focus {
		border-color: var(--accent);
	}
	.send {
		display: grid;
		place-items: center;
		flex: none;
		width: 36px;
		height: 36px;
		border: none;
		border-radius: 50%;
		background: transparent;
		color: var(--text-muted);
		cursor: pointer;
	}
	.send :global(svg) {
		width: 20px;
		height: 20px;
	}
	.send.on {
		background: var(--accent);
		color: var(--text-on-accent);
	}
	.send.on :global(svg) {
		width: 17px;
		height: 17px;
	}
	.hint {
		text-align: center;
		line-height: 1.6;
	}
	.send:disabled {
		cursor: default;
	}
	.html-card {
		width: min(100%, 360px);
	}
	.folded-b {
		border: 1px dashed var(--border-strong);
		background: var(--surface-2) !important;
		color: var(--text-muted) !important;
		font-size: 12px;
		cursor: pointer;
	}
	.attach-strip {
		display: flex;
		gap: 8px;
		padding: 6px 12px;
		background: var(--surface-2);
		border-top: 1px solid var(--border);
		overflow-x: auto;
	}
	.attach-item {
		position: relative;
		width: 56px;
		height: 56px;
		flex: none;
		border-radius: 10px;
		overflow: hidden;
		border: 1px solid var(--border);
	}
	.attach-item img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	.attach-item button {
		position: absolute;
		top: 2px;
		right: 2px;
		display: grid;
		place-items: center;
		width: 18px;
		height: 18px;
		padding: 0;
		border: none;
		border-radius: 50%;
		background: rgb(0 0 0 / 0.65);
		color: #fff;
		cursor: pointer;
	}
	.attach-item button :global(svg) {
		width: 11px;
		height: 11px;
	}
	.imp-banner {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 6px 14px;
		background: var(--warning-soft);
		color: var(--warning);
		font-size: 12px;
	}
	.imp-banner span {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.imp-banner :global(svg) {
		width: 14px;
		height: 14px;
	}
	.imp-banner button {
		border: none;
		background: none;
		color: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.plus-btn {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		flex: none;
		border: none;
		border-radius: 50%;
		background: var(--bg-sunken);
		color: var(--text-muted);
		cursor: pointer;
		transition: transform 150ms ease, background var(--duration-fast) var(--ease);
	}
	.plus-btn.on {
		transform: rotate(45deg);
		background: var(--accent-soft);
		color: var(--accent);
	}
	.plus-btn :global(svg) {
		width: 18px;
		height: 18px;
	}
	/* 캡처 (5-K-4): 고르는 동안 고른 것 표시, 찍을 때는 고른 것만 */
	.capture-mode .line[data-capture-id] {
		cursor: pointer;
		border-radius: var(--radius-md);
	}
	.capture-mode .line[data-capture-id] > :global(*) {
		pointer-events: none;
	}
	.capture-mode:not(.shooting) .line[data-picked] {
		background: var(--accent-soft);
		outline: 2px solid var(--accent);
	}
	.shooting .line:not([data-picked]),
	.shooting .sc-bubble-group:not(:has(.line[data-picked])),
	.shooting .line:not([data-picked]) + .chips,
	.shooting .date:not(.keep-date) {
		display: none;
	}
	.anon .av-btn,
	.anon .name {
		visibility: hidden;
	}
	.input[hidden] {
		display: none;
	}
	.silent-banner {
		background: var(--surface-2);
		color: var(--text-muted);
	}
	.av-btn {
		padding: 0;
		border: none;
		background: none;
		cursor: pointer;
		border-radius: 50%;
		display: inline-flex;
		flex: none;
	}
	.inline-edit {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		width: 100%;
		margin-top: 4px;
	}
	.bubble-edit {
		min-width: min(260px, 75vw);
		max-width: 100%;
		padding: 8px;
		border-radius: 12px;
		background: var(--surface, #fff);
		color: var(--text, #191919);
		box-shadow: var(--shadow-sm);
	}
	.inline-edit-btns {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
	}
	/* 대화 상대 이름 + 대화방 링크 한 줄, 그 아래 지금 하는 일 */
	.room-title {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 2px;
		min-width: 0;
	}
	.title-row {
		display: flex;
		align-items: center;
		gap: 6px;
		max-width: 100%;
		min-width: 0;
	}
	.room-bar .title-row strong {
		flex: 0 1 auto;
	}
	.b.rich {
		white-space: normal;
	}
	/* 말풍선 아래 칩 (5-M-1) */
	.chips {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
		justify-content: flex-end;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		height: 22px;
		padding: 0 8px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--surface-2);
		color: var(--text-muted);
		font-size: var(--text-xs);
		line-height: 1;
	}
	.chip.react {
		border-color: var(--accent);
		background: var(--accent-soft);
		color: var(--text);
	}
	.chip .emo {
		font-size: 0.95rem;
	}
	.chip :global(svg) {
		width: 12px;
		height: 12px;
	}
	.orphan-note {
		margin: 0;
		padding: var(--space-3);
		border-top: 1px solid var(--border);
		color: var(--text-muted);
		font-size: var(--text-sm);
		text-align: center;
	}
</style>
