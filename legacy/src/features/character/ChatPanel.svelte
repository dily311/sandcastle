<script lang="ts">
	import { isChatProfile } from "$features/settings/providers";
	import { _ } from "svelte-i18n";
	import { regexVersion } from "$shared/stores/regexVersion.svelte";
	import { FileSearch, Palette, CalendarRange, ChevronDown, ChevronRight, GripVertical, Bookmark, IdCard, Pencil, Plus, Search, Sparkles, Trash2, UserCog, X } from "@lucide/svelte";
	import { Avatar, Badge, Button, Dialog, HelpTip, IconButton, ProfilePicker, SearchSelect, Switch, type ProfileOption } from "$shared/ui";
	import { fileSrc } from "$shared/ipc/file";
	import { castStore } from "./castStore.svelte";
	import { castFit } from "$features/cast/cast.svelte";
	import { overrideKey, phoneSchedule, scheduleKey } from "$features/phone/schedule.svelte";
	import { bookmarks, bookmarksOf, onCurrentSwipe, type ChatBookmark } from "./bookmarks";
	import { importPresetPaths } from "$features/settings/presetImport";
	import ChatAssetsTab from "./ChatAssetsTab.svelte";
	import ChatTocTab from "./ChatTocTab.svelte";
	import ChatCastTab from "$features/cast/ChatCastTab.svelte";
	import NotesPanel from "./NotesPanel.svelte";
	import BranchTree from "./BranchTree.svelte";
	import BookPicker from "$features/lorebook/BookPicker.svelte";
	import ContextMeter from "./ContextMeter.svelte";
	import ModelPicker from "$features/settings/ModelPicker.svelte";
	import OptionLock from "./OptionLock.svelte";
	import VariablesPanel from "./VariablesPanel.svelte";
	import StickerEditDialog from "$features/status/StickerEditDialog.svelte";
	import StickerFace from "$features/status/StickerFace.svelte";
	import { stickerGroups, stickerId, stickerLabel } from "$features/status/sticker";
	import type { Block } from "./format";
	import { currentStatusBlocks } from "$features/status/current";
	import { statusView } from "$features/status/statusView.svelte";
	import { layout } from "$app/layout.svelte";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import ExportButton from "./ExportButton.svelte";
	import PresetInline from "$features/settings/PresetInline.svelte";
	import RegexEditDialog from "$features/settings/RegexEditDialog.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import type { ContextUsage, ModelPriceInfo } from "$ipc/bindings";
	import { panel } from "$app/panel.svelte";
	import { nav } from "$app/nav.svelte";
	import type { RegexScript_Serialize as RegexScript, Value } from "$ipc/bindings";
	import { call, commands } from "$shared/ipc/client";
	import { drops, extOf, storeFile } from "$app/drop.svelte";
	import { Sortable, moveItem } from "$shared/dnd/sortable.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { convActions } from "./actions";
	import { plugins } from "$shared/stores/plugins.svelte";
	import { library, type Conversation } from "./library.svelte";
	import { metaOf, type ChatSession } from "./session.svelte";
	import MemoryIndex from "$features/memory/MemoryIndex.svelte";
	import SummaryPanel from "$features/memory/SummaryPanel.svelte";
	import MemorySummaryCard from "$features/memory/MemorySummaryCard.svelte";
	import MemorySearch from "$features/memory/MemorySearch.svelte";
	import MemoryGraphList from "$features/memory/MemoryGraphList.svelte";
	import ConversationProfileCard from "$features/memory/ConversationProfileCard.svelte";
	import AiNotesCard from "$features/memory/AiNotesCard.svelte";
	import QuickReplyList from "$features/slash/QuickReplyList.svelte";
	import ThemePanel from "./ThemePanel.svelte";
	import SentPromptDialog from "./SentPromptDialog.svelte";
	import ScheduleCard from "$features/phone/ScheduleCard.svelte";
	import { chatPhone } from "$features/phone/chatPhone.svelte";
	import ScheduleDot from "$features/phone/ScheduleDot.svelte";
	import CastScheduleBatchDialog from "$features/phone/CastScheduleBatchDialog.svelte";
	import AppointmentsCard from "./AppointmentsCard.svelte";
	import ChatPhoneView from "$features/phone/ChatPhoneView.svelte";
	import { pluginSetting } from "$shared/stores/aiTools.svelte";

	interface Props {
		conv: Conversation;
		session: ChatSession;
		chapters: Record<string, number>;
		/** 메시지로 이동. 북마크면 그 글이 있는 자리로 */
		onjump: (messageId: string, mark?: ChatBookmark) => void;
		/** 북마크한 글을 이미지 카드로 */
		oncard?: (mark: ChatBookmark) => void;
		/** 다른 대화 열기 (주면 그 메시지로) */
		onopen: (id: string, messageId?: string) => void;
		/** "나" 고르기를 바꿔 끼움 (폰: 폰 주인). 없으면 이 대화의 페르소나 */
		me?: { label: string; options: ProfileOption[]; value: string | null; hint?: string; onchange: (id: string) => void };
		/** 입력칸 글 (빠른 답장 탭이 넣거나 {{input}}으로 읽음) */
		draft?: { get: () => string; set: (v: string) => void };
		/** 읽기 화면에서 지금 읽는 메시지 (5-E-6-1): 목차가 그 메시지·챕터를 표시 */
		reading?: string | null;
		/** 읽기 화면: 그 메시지 시점의 상태창 (없으면 가장 최근) */
		status?: Block[];
	}
	let { conv, session, chapters, onjump, oncard, onopen, me, draft, reading = null, status }: Props = $props();

	const memoText = $derived.by(() => {
		const m = (conv.meta as { memory?: string } | null)?.memory ?? "";
		return m === "off" ? "" : m;
	});

	// ---- 대화 설정: API → 프리셋 → 페르소나 ----
	const DEFAULT = "";
	const apiOptions = $derived([{ value: DEFAULT, label: $_("chatPanel.appDefault") }, ...library.apis.filter(isChatProfile).map((a) => ({ value: a.id, label: a.model ? `${a.name} · ${a.model}` : `${a.name} (${a.provider})` }))]);
	const presetOptions = $derived([{ value: DEFAULT, label: $_("chatPanel.appDefault") }, ...library.presets.map((p) => ({ value: p.id, label: p.name }))]);
	function setOption(p: { apiProfileId?: string; promptPresetId?: string; personaId?: string; model?: string | null }) {
		void library.setOptions(conv.id, {
			personaId: p.personaId ?? conv.personaId,
			promptPresetId: (p.promptPresetId ?? conv.promptPresetId ?? "") || null,
			apiProfileId: (p.apiProfileId ?? conv.apiProfileId ?? "") || null,
			// 모델은 API에 딸린 이름: API를 바꾸면 백엔드가 초기화하므로 그대로 보낸다 (ADR-020)
			model: p.model !== undefined ? p.model : (conv.model ?? null),
		});
	}
	// 이 대화가 쓰는 API 프로필 (대화에 정한 것, 없으면 앱 기본값) — 모델 고르기가 그 프로필의 목록을 보여준다
	const effectiveApi = $derived(library.apis.find((a) => isChatProfile(a) && a.id === (conv.apiProfileId || appSetting.value?.selectedApiProfile || "")));
	/** 지금 쓰는 모델: 모델이 잠긴 대화는 대화의 것, 풀린 대화는 전역 모델 (API와 독립 저장) */
	const shownModel = $derived(conv.model || appSetting.value?.selectedModel || null);
	/** 지금 쓰는 추론 강도: 모델과 함께 잠근 대화는 대화의 것, 풀린 대화는 전역 */
	const effort = $derived(
		(conv.model
			? ((conv.meta as { reasoningEffort?: string | null } | null)?.reasoningEffort ?? "auto")
			: (appSetting.value?.reasoningEffort ?? "auto")) as string,
	);
	/** 모델 고르기: 모델이 잠긴 대화는 이 대화에, 풀린 대화는 전역 모델. 폰 대화는 이 대화에 저장 */
	function pickModel(model: string | null) {
		if (!lockedModel) return void appSetting.update({ selectedModel: model });
		setOption({ model });
	}

	const character = $derived(library.character(conv.characterId));
	const persona = $derived(library.persona(library.convPersonaId(conv)) ?? library.personas[0]);

	// ---- 컨텍스트 사용량: 지금 대화·설정 상태로 계산 ----
	let usage = $state<ContextUsage | null>(null);
	let usageSeq = 0;
	async function loadUsage() {
		const seq = ++usageSeq;
		const next = await call(commands.contextUsage(conv.id), { source: "chat", silent: true }).catch(() => null);
		if (seq === usageSeq) usage = next;
	}
	const msgUsageStamp = $derived(session.messages.map((m) => `${m.id}:${m.updatedAt}:${m.content.length}:${metaOf(m).hidden ? 1 : 0}`).join(","));
	const assetUsageStamp = $derived((library.images[conv.characterId] ?? []).map((a) => `${a.id}:${a.key}:${a.enabled ? 1 : 0}:${a.folder}`).join(","));
	$effect(() => {
		void conv.id;
		void conv.apiProfileId;
		void conv.promptPresetId;
		void conv.personaId;
		void conv.worldInfoIds;
		void conv.meta;
		void character?.defaultPromptPresetId;
		void character?.description;
		void character?.exampleDialogue;
		void character?.systemPromptOverride;
		void character?.worldInfoIds;
		void persona?.id;
		void persona?.description;
		void appSetting.value?.selectedApiProfile;
		void appSetting.value?.selectedPreset;
		void appSetting.value?.cgGroupVariants;
		void library.assetVersion[conv.characterId];
		void assetUsageStamp;
		void msgUsageStamp;
		void regexVersion.n;
		void plugins.on("chat.images");
		void plugins.on("memory");
		void pluginSetting.value?.memory?.mode;
		void plugins.on("imagegen");
		void pluginSetting.value?.imageGen?.autoGenerate;
		void plugins.on("status");
		void mgVersion;
		if (!session.busy) void loadUsage();
	});
	$effect(() => {
		if (plugins.on("memory") && !pluginSetting.value) void pluginSetting.load();
	});

	let mgVersion = $state(0);
	/** 기억 만들기가 끝날 때마다 올림 (기억 목록 다시 읽기) */
	let storyRuns = $state(0);
	let memSearchOpen = $state(false);
	/** 메모리 탭 맨 위 '메모 추가' 버튼이 여는 단기기억 카드 (M94) */
	let aiNotesCard = $state<ReturnType<typeof AiNotesCard> | null>(null);
	/** 메모리 탭 맨 위 '기억 보드' 버튼이 여는 장기기억 목록 (M95) */
	let memoryGraphList = $state<ReturnType<typeof MemoryGraphList> | null>(null);
	const notesOn = $derived(!!pluginSetting.value?.memory?.aiNotes && !(conv.mode === "phone" && conv.hostConversationId));
	let focusedMemoryNodeId = $state<string | null>(null);
	function jumpToMemoryNode(nodeId: string) {
		focusedMemoryNodeId = nodeId;
		panel.tab = "memory";
	}

	// 프리셋: 컨텍스트 탭 아래에 바로 편집기 (PresetInline)
	const activePresetId = $derived(conv.promptPresetId || usage?.presetId || null);
	// 예상 비용용 모델 단가 (모델이 바뀔 때마다 조회)
	const activeModel = $derived(shownModel || effectiveApi?.model || null);
	let modelPrice = $state<ModelPriceInfo | null | undefined>(undefined);
	let priceSeq = 0;
	$effect(() => {
		const m = activeModel;
		const seq = ++priceSeq;
		if (!m) {
			modelPrice = undefined;
			return;
		}
		modelPrice = undefined;
		void call(commands.getModelPrice(m), { source: "chat", silent: true })
			.then((r) => {
				if (seq === priceSeq) modelPrice = r;
			})
			.catch(() => {
				if (seq === priceSeq) modelPrice = null;
			});
	});
	// 보낼 프롬프트 미리보기 (5-O-1)
	let previewPrompt = $state<{ msg: null; data: Awaited<ReturnType<ChatSession["sentPrompt"]>> } | null>(null);
	async function openPreview() {
		const data = await call(commands.previewPrompt(conv.id, draft?.get() ?? ""), { source: "chat" });
		previewPrompt = { msg: null, data };
	}

	const draftTokens = $derived.by(() => {
		const t = draft?.get().trim() ?? "";
		if (!t) return 0;
		let ascii = 0;
		let nonAscii = 0;
		for (const ch of t) {
			if (ch.charCodeAt(0) < 128) ascii++;
			else nonAscii++;
		}
		return Math.ceil(ascii / 4 + nonAscii / 1.5);
	});

	// ---- 자물쇠 (5-E-29, ADR-028): 이 대화 > 캐릭터 기본 > 전역. 잠김 = 이 대화에 값이 있음 ----
	// 폰 대화도 일반 대화와 동일하게 자물쇠로 고정/해제 가능
	const lockedApi = $derived(!!conv.apiProfileId);
	const lockedModel = $derived(!!conv.model);
	const lockedPreset = $derived(!!conv.promptPresetId);
	const lockedPersona = $derived(!!conv.personaId);
	const charPreset = $derived(character?.defaultPromptPresetId || null);
	/** 풀렸을 때 쓰는 프리셋: 캐릭터 기본 → 전역 (백엔드와 같은 순서) */
	const shownPreset = $derived(conv.promptPresetId || charPreset || appSetting.value?.selectedPreset || null);
	const presetFrom = $derived(charPreset ? $_("chatPanel.fromCharDefault") : $_("chatPanel.fromGlobal"));
	const personaFrom = $derived($_("chatPanel.fromGlobal"));
	/** API만 단독으로 이 대화에 고정/해제 */
	function toggleApi() {
		if (lockedApi) setOption({ apiProfileId: "" });
		else if (effectiveApi) setOption({ apiProfileId: effectiveApi.id });
	}
	/** 모델과 추론 강도를 함께 이 대화에 고정/해제 */
	function toggleModel() {
		if (lockedModel) {
			setOption({ model: null });
			void library.patchMeta(conv.id, { reasoningEffort: null });
		} else if (shownModel) {
			setOption({ model: shownModel });
			void library.patchMeta(conv.id, { reasoningEffort: effort });
		}
	}
	function togglePreset() {
		if (lockedPreset) setOption({ promptPresetId: "" });
		else if (shownPreset) setOption({ promptPresetId: shownPreset });
	}
	function togglePersona() {
		setOption({ personaId: lockedPersona ? "" : library.convPersonaId(conv) });
	}
	// ---- 고르기 (5-E-29-3, ADR-028 갱신): 잠근 줄은 이 대화에, 풀린 줄은 언제나 전역에 ----
	// 캐릭터 전용 값은 캐릭터 편집에서만 바꾼다. 풀린 줄이 캐릭터 전용 값을 쓰고 있으면 전역을 바꿔도 이 대화는 그대로임을 알린다
	function charStillWins(kind: string, name: string | undefined) {
		toasts.info($_("chatPanel.charStillWins", { values: { kind, name: name ?? "?" } }));
	}
	function pickApi(id: string) {
		if (!lockedApi) return void appSetting.update({ selectedApiProfile: id || null });
		setOption({ apiProfileId: id });
	}
	function pickEffort(v: string) {
		if (!lockedModel) return void appSetting.update({ reasoningEffort: v === "auto" ? null : v });
		void library.patchMeta(conv.id, { reasoningEffort: v });
	}
	async function pickPreset(id: string) {
		if (lockedPreset) return setOption({ promptPresetId: id });
		await appSetting.update({ selectedPreset: id || "default" });
		if (charPreset && charPreset !== id) charStillWins($_("chatPanel.kindPreset"), library.presets.find((p) => p.id === charPreset)?.name);
	}
	async function pickPersona(id: string) {
		if (lockedPersona) return setOption({ personaId: id });
		await library.setDefaultPersona(id);
	}
	const personaOptions = $derived<ProfileOption[]>(library.personas.map((p) => ({ id: p.id, name: p.name, display: p.alias, avatar: p.avatar, avatarFit: p.avatarFit, color: p.color, description: p.description })));

	// ---- 정규식: 이 대화에 걸리는 것 (전역 + 이 캐릭터 + 이 프리셋) ----
	let scripts = $state<RegexScript[]>([]);
	$effect(() => {
		void conv.id;
		void regexVersion.n;
		void call(commands.listRegexScripts(), { source: "regex", silent: true })
			.then((r) => (scripts = r))
			.catch(() => (scripts = []));
	});
	const applied = $derived(
		scripts.filter(
			(s) =>
				s.scope === "global" ||
				(s.scope === "character" && s.scopeId === conv.characterId) ||
				(s.scope === "preset" && !!shownPreset && s.scopeId === shownPreset),
		),
	);
	const scopeName = $derived({ global: $_("chatPanel.scopeGlobal"), character: $_("chatPanel.scopeChar"), preset: $_("chatPanel.scopePreset") } as const);
	// 적용 순서: 전역 → 프리셋 → 캐릭터, 같은 범위 안에서는 sortOrder (regex_processor.rs와 같음)
	const SCOPES = ["global", "preset", "character"] as const;
	const groups = $derived(SCOPES.map((scope) => ({ scope, list: applied.filter((s) => s.scope === scope).sort((a, b) => a.sortOrder - b.sortOrder) })).filter((g) => g.list.length));
	async function reorder(scope: string, from: number, to: number) {
		const list = moveItem(groups.find((g) => g.scope === scope)?.list ?? [], from, to);
		for (const [i, s] of list.entries()) {
			if (s.sortOrder === i * 10) continue;
			const saved = await call(commands.upsertRegexScript({ ...s, sortOrder: i * 10 }), { source: "regex" });
			scripts = scripts.map((x) => (x.id === s.id ? saved : x));
		}
		regexVersion.bump();
	}
	const sorters = Object.fromEntries(SCOPES.map((scope) => [scope, new Sortable((from, to) => void reorder(scope, from, to))])) as Record<(typeof SCOPES)[number], Sortable>;
	// 정규식 바로 편집 (설정 화면과 같은 대화상자)
	let regexEditor: RegexEditDialog | undefined = $state();
	function onRegexSaved(saved: RegexScript) {
		scripts = scripts.some((x) => x.id === saved.id) ? scripts.map((x) => (x.id === saved.id ? saved : x)) : [...scripts, saved];
	}
	// 상태창 정규식 (5-F-5-1): 화면에만 쓰는 정규식 중 "상태창으로" 고른 것의 결과는 고정 자리로
	const statusRegexes = $derived(applied.filter((s) => s.target === "display" && s.enabled));
	const isStatusRegex = (s: RegexScript) => !!(s.extraJson as { statusWindow?: boolean } | null)?.statusWindow;
	
	/** 상태 탭의 상태창: 가장 최근 메시지의 것 (5-F-4-2) */
	const selectedPinKeys = $derived(new Set(statusRegexes.filter(isStatusRegex).map((s) => `status:${s.id}`)));
	// 컨텍스트 탭 안내 (폰 개편 5단계): 대화방 폰 ↔ 대화방은 최근 내용·공유 기억이 서로 들어가고, 전역 폰은 따로 논다
	const phoneLinkNote = $derived.by(() => {
		if (!plugins.on("phone")) return "";
		if (conv.mode === "phone") {
			const host = conv.hostConversationId ? library.conversation(conv.hostConversationId) : undefined;
			return host ? $_("chatPanel.phoneNoteHosted", { values: { title: host.title } }) : $_("chatPanel.phoneNoteGlobal");
		}
		const n = library.conversations.filter((c) => c.mode === "phone" && c.hostConversationId === conv.id).length;
		return n ? $_("chatPanel.phoneNoteHost", { values: { n } }) : "";
	});
	const statusBlocks = $derived(panel.tab !== "status" ? [] : (status ?? currentStatusBlocks(conv, session.messages, session.display, plugins.on("html"), undefined, selectedPinKeys)));
	// 상태창 스티커 (사용자 요청): 상태창마다 하나, 모양은 캐릭터마다 따로
	const statusNames = $derived(Object.fromEntries(statusRegexes.map((s) => [`status:${s.id}`, s.name])));
	const statusStickers = $derived(
		stickerGroups(statusBlocks).map((g) => ({
			id: stickerId(conv.characterId, g.key),
			label: stickerLabel(g.key, statusNames, { status: $_("statusUi.winSingle"), template: $_("statusUi.templateName") }),
		})),
	);
	const statusRows = $derived([
		...statusStickers
			.filter((st) => !statusRegexes.some((s) => isStatusRegex(s) && st.id === stickerId(conv.characterId, `status:${s.id}`)))
			.map((st) => ({ ...st, regex: null as RegexScript | null })),
		...statusRegexes.filter(isStatusRegex).map((s) => ({
			id: stickerId(conv.characterId, `status:${s.id}`),
			label: s.name,
			regex: s,
		})),
	]);
	let statusRegexAddOpen = $state(false);
	let statusRegexQuery = $state("");
	const availableStatusRegexes = $derived(
		statusRegexes.filter((s) => !isStatusRegex(s) && s.name.toLocaleLowerCase().includes(statusRegexQuery.trim().toLocaleLowerCase())),
	);
	let editingSticker = $state<{ id: string; label: string } | null>(null);
	function toggleStatusRegexAdd() {
		statusRegexAddOpen = !statusRegexAddOpen;
		statusRegexQuery = "";
	}
	function addStatusRegex(s: RegexScript) {
		void toggleStatusRegex(s, true);
		statusRegexAddOpen = false;
		statusRegexQuery = "";
	}

	async function toggleStatusRegex(s: RegexScript, on: boolean) {
		const plain = JSON.parse(JSON.stringify(s)) as RegexScript;
		const extraJson: Record<string, Value> = { ...((plain.extraJson as Record<string, Value> | null) ?? {}) };
		if (on) extraJson.statusWindow = true;
		else delete extraJson.statusWindow;
		const saved = await call(commands.upsertRegexScript({ ...plain, extraJson }), { source: "regex" });
		regexVersion.bump();
		scripts = scripts.map((x) => (x.id === s.id ? saved : x));
	}
	async function toggleScript(s: RegexScript, enabled: boolean) {
		const saved = await call(commands.upsertRegexScript({ ...s, enabled }), { source: "regex" });
		regexVersion.bump();
		scripts = scripts.map((x) => (x.id === s.id ? saved : x));
	}
	async function removeScript(s: RegexScript) {
		if (!(await confirmAction({ title: $_("chatPanel.deleteRegexTitle"), message: $_("chatPanel.deleteRegexMsg", { values: { name: s.name } }), confirmLabel: $_("common.delete"), danger: true }))) return;
		await call(commands.deleteRegexScript(s.id), { source: "regex" });
		regexVersion.bump();
		scripts = scripts.filter((x) => x.id !== s.id);
	}

	/** 오른쪽 패널 영역 (파일 끌어다 놓기를 이 안에서만 받음) */
	const panelZone = () => document.querySelector(".side-panel, .sheet");

	// 프리셋 탭: 패널에 끌어다 놓은 프리셋 JSON을 가져와 이 대화에 적용
	$effect(() => {
		if (panel.tab !== "context") return;
		return drops.register({
			priority: 2,
			zone: panelZone,
			label: $_("chatPanel.dropPresetLabel"),
			hint: $_("chatPanel.dropPresetHint"),
			accept: (f) => extOf(f) === "json",
			ondrop: async (files) => {
				const paths = await Promise.all(files.map((f) => storeFile(f)));
				const id = await importPresetPaths(paths).catch(() => null);
				if (id) {
					setOption({ promptPresetId: id });
					toasts.info($_("chatPanel.presetAppliedToast"));
				}
			},
		});
	});

	// ---- 북마크 ----
	const marks = $derived(bookmarksOf(conv));
	let showBookmarks = $state(false);
	const msgNo = $derived(new Map(session.messages.map((m, i) => [m.id, i + 1])));
	const msgById = $derived(new Map(session.messages.map((m) => [m.id, m])));
	/** 북마크가 어느 스와이프의 것인지 (스와이프가 하나뿐이면 말하지 않음) */
	function swipeLabel(b: ChatBookmark): string {
		const m = msgById.get(b.messageId);
		const total = m ? (metaOf(m).swipes?.length ?? 0) : 0;
		return b.swipeId !== undefined && total > 1 ? $_("chatPanel.swipeLabel", { values: { cur: b.swipeId + 1, total } }) : "";
	}
	const onShownSwipe = (b: ChatBookmark) => {
		const m = msgById.get(b.messageId);
		return !m || onCurrentSwipe(b, metaOf(m).swipeId ?? 0);
	};

	// 다인봇 일과 탭: 활성 출연진이 있으면 출연진만(메인 봇은 세계관 카드이므로 제외), 없으면 메인 캐릭터
	$effect(() => {
		if (panel.tab === "schedule" && plugins.on("schedule")) {
			castStore.ensure(conv.id, conv.characterId);
			void phoneSchedule.loadOverrides(conv.id);
		}
	});
	const activeScheduleCast = $derived.by(() => {
		const out: { id: string; key: string; base: string; shared: boolean; name: string; avatar: string | null; fit: ReturnType<typeof castFit>; color: string | null }[] = [];
		for (const m of castStore.byConv[conv.id] ?? []) {
			if (!m.enabled || m.offHere) continue;
			const base = scheduleKey("cast", m.id);
			if (!base) continue;
			// 캐릭터 출연진은 이 대화방 몫 일과가 있으면 그것 (M97-12). 대화방 출연진은 원래 이 대화방 것
			const key = m.characterId ? (phoneSchedule.keyIn("cast", m.id, conv.id) ?? base) : base;
			out.push({ id: m.id, key, base, shared: !!m.characterId, name: m.name, avatar: m.avatar, fit: castFit(m.avatarFit), color: m.color });
		}
		return out;
	});
	/** 이 대화만의 일과 만들기: 공통 일과를 복사해 시작 (M97-12) */
	async function forkSchedule(p: { base: string }) {
		const own = overrideKey(p.base, conv.id);
		const slots = await call(commands.getPhoneSchedule(p.base), { source: "phone" });
		if (slots.length) await call(commands.setPhoneSchedule(own, slots), { source: "phone" });
		phoneSchedule.markOverride(conv.id, own, true);
		await phoneSchedule.refresh([own]);
		scheduleReloadSeq += 1;
	}
	/** 이 대화만의 일과를 지우고 공통 일과로 */
	async function unforkSchedule(p: { base: string; name: string }) {
		const ok = await confirmAction({
			title: $_("phoneSchedule.unforkTitle"),
			message: $_("phoneSchedule.unforkMsg", { values: { name: p.name } }),
			confirmLabel: $_("phoneSchedule.unforkConfirm"),
		});
		if (!ok) return;
		const own = overrideKey(p.base, conv.id);
		await call(commands.setPhoneSchedule(own, []), { source: "phone" });
		phoneSchedule.markOverride(conv.id, own, false);
		await phoneSchedule.refresh([p.base]);
		scheduleReloadSeq += 1;
	}
	const isMultiSchedule = $derived(activeScheduleCast.length > 0);
	let openScheduleKey = $state<string | null>(null);
	let batchScheduleOpen = $state(false);
	let scheduleReloadSeq = $state(0);
	$effect(() => {
		void conv.id;
		openScheduleKey = null;
	});
	$effect(() => {
		if (panel.tab !== "schedule" || !plugins.on("schedule")) return;
		const keys = isMultiSchedule ? activeScheduleCast.map((p) => p.key) : [conv.characterId].filter(Boolean);
		if (!keys.length) return;
		return phoneSchedule.track(keys);
	});
</script>


	{#if panel.tab === "phone" && plugins.on("phone") && conv.mode !== "phone"}
		<!-- 대화방 폰: 패널을 꽉 채움 (여백 없음) -->
		<!-- 대화방을 옮기면 폰도 그 대화방 것으로 새로 (열어 둔 폰 대화방이 남지 않게) -->
		{#key conv.id}
			<ChatPhoneView {conv} />
		{/key}
	{:else if panel.tab === "schedule" && plugins.on("schedule")}
		<!-- 일과 (5-O-6-1): 다인봇이면 출연진 캐릭터 리스트(메인 봇은 세계관 설명이므로 제외), 단일 캐릭터면 기존 카드 -->
		<div class="panel-body">
			{#if isMultiSchedule}
				<div class="sched-batch-bar">
					<Button size="sm" variant="secondary" block onclick={() => (batchScheduleOpen = true)}>
						{#snippet icon()}<Sparkles />{/snippet}{$_("phoneSchedule.batchBtn")}
					</Button>
				</div>
				<ul class="sched-list" aria-label={$_("phoneSchedule.personPickAria")}>
					{#each activeScheduleCast as p (p.id)}
						{@const expanded = openScheduleKey === p.id}
						<li class="sched-item" class:open={expanded}>
							<button
								type="button"
								class="sched-item-head"
								aria-expanded={expanded}
								onclick={() => (openScheduleKey = expanded ? null : p.id)}
							>
								{#if expanded}<ChevronDown />{:else}<ChevronRight />{/if}
								<Avatar name={p.name} src={fileSrc(p.avatar)} fit={p.fit} color={p.color} size={32} />
								<span class="sched-item-info">
									<strong class="sched-item-name">{p.name}</strong>
									<ScheduleDot characterId={p.key} compact />
								</span>
							</button>
							{#if expanded}
								<div class="sched-item-body">
									{#if p.shared}
										<!-- 캐릭터 출연진: 공통 일과 / 이 대화만의 일과 (M97-12) -->
										<div class="sched-scope">
											{#if p.key !== p.base}
												<Badge tone="accent">{$_("phoneSchedule.ownBadge")}</Badge>
												<Button size="sm" variant="ghost" onclick={() => void unforkSchedule(p)}>{$_("phoneSchedule.unforkBtn")}</Button>
											{:else}
												<Badge>{$_("phoneSchedule.sharedBadge")}</Badge>
												<Button size="sm" variant="ghost" onclick={() => void forkSchedule(p)}>{#snippet icon()}<CalendarRange />{/snippet}{$_("phoneSchedule.forkBtn")}</Button>
											{/if}
										</div>
									{/if}
									{#key scheduleReloadSeq}
										<ScheduleCard
											characterId={p.key}
											subjectName={p.name}
											proactive={conv.mode !== "phone" && chatPhone.proactive(conv.id, "cast", p.id)}
											onproactive={conv.mode !== "phone" && plugins.on("phone") ? (on) => void chatPhone.setProactive(conv.id, "cast", p.id, on) : undefined} />
									{/key}
									<AppointmentsCard characterId={p.base} personaId={library.convPersonaId(conv)} conversationId={conv.id} />
								</div>
							{/if}
						</li>
					{/each}
				</ul>
				<CastScheduleBatchDialog
					bind:open={batchScheduleOpen}
					characterId={conv.characterId}
					hostConversationId={conv.id}
					members={activeScheduleCast}
					ondone={() => (scheduleReloadSeq += 1)}
				/>
			{:else}
				<section>
					<h4>{$_("phoneUi.scheduleOf", { values: { name: library.character(conv.characterId)?.name ?? "" } })}</h4>
					<ScheduleCard
						characterId={conv.characterId}
						subjectName={library.character(conv.characterId)?.name ?? ""}
						proactive={conv.mode !== "phone" && chatPhone.proactive(conv.id, "character", conv.characterId)}
						onproactive={conv.mode !== "phone" && plugins.on("phone") ? (on) => void chatPhone.setProactive(conv.id, "character", conv.characterId, on) : undefined} />
				</section>
				<!-- 약속 (5-O-6-2) -->
				<AppointmentsCard characterId={conv.characterId} personaId={library.convPersonaId(conv)} conversationId={conv.id} />
			{/if}
		</div>
	{:else if panel.tab === "theme"}
		<ThemePanel {conv} />
	{:else if panel.tab === "quickreply" && draft}
		<div class="panel-body">
			<QuickReplyList {session} {conv} getDraft={draft.get} setDraft={draft.set} />
		</div>
	{:else if panel.tab === "status" && plugins.on("status")}
		<div class="panel-body">
			<section class="status-pin">
				<div class="status-title">
					<h4>{$_("chatPanel.statusRegexHeading")}</h4>
					<IconButton
						label={$_("ui.chipAdd", { values: { label: $_("chatPanel.statusRegexHeading") } })}
						size="sm"
						disabled={!statusRegexAddOpen && !statusRegexes.some((s) => !isStatusRegex(s))}
						onclick={toggleStatusRegexAdd}
					><Plus /></IconButton>
				</div>
				{#if statusRegexAddOpen}
					<div class="status-regex-picker">
						<div class="status-regex-search">
							<Search aria-hidden="true" />
							<input bind:value={statusRegexQuery} type="search" placeholder={$_("common.search")} aria-label={$_("common.search")} />
						</div>
						<div class="status-regex-options">
							{#each availableStatusRegexes as s (s.id)}
								<button type="button" onclick={() => addStatusRegex(s)}>{s.name}</button>
							{:else}
								<p>{$_("common.noResults")}</p>
							{/each}
						</div>
					</div>
				{/if}
				<ul class="sticker-list" aria-label={$_("chatPanel.statusStickerHeading")}>
					{#each statusRows as row (row.id)}
						<li>
							<StickerFace look={statusView.look(row.id)} size={32} />
							<span class="sticker-name">{row.label}</span>
							<IconButton label={$_("statusUi.stickerEdit")} size="sm" onclick={() => (editingSticker = row)}><Palette /></IconButton>
							{#if row.regex}
								<IconButton label={$_("ui.chipRemove", { values: { label: row.label } })} size="sm" onclick={() => void toggleStatusRegex(row.regex!, false)}><X /></IconButton>
							{/if}
						</li>
					{:else}
						<li class="none">{$_("chatPanel.statusNoWindowHint")}</li>
					{/each}
				</ul>
				{#if editingSticker}
					<StickerEditDialog open id={editingSticker.id} label={editingSticker.label} onclose={() => (editingSticker = null)} />
				{/if}
			</section>
			<VariablesPanel {conv} messages={session.messages} onjump={(id) => onjump(id)} />
		</div>
	{:else if panel.tab === "cast"}
		<div class="panel-body"><ChatCastTab conversationId={conv.id} /></div>
	{:else if panel.tab === "assets"}
		<ChatAssetsTab characterId={conv.characterId} {shownPreset} convId={conv.id} />
	{:else if panel.tab === "branches"}
		<BranchTree {conv} {onopen} />
	{:else if panel.tab === "toc"}
		<div class="toc-wrap">
			<ChatTocTab {conv} {session} {chapters} {reading} {onjump} bind:showBookmarks>
				{#snippet bookmarksView()}
					<ol class="marks">
						{#each [...marks].reverse() as b (b.id)}
							<li class:dim={!onShownSwipe(b)}>
								<button class="mark" onclick={() => onjump(b.messageId, b)} title={onShownSwipe(b) ? $_("chatPanel.jumpToTextTitle") : $_("chatPanel.jumpOtherSwipeTitle")} disabled={!msgNo.has(b.messageId)}>
									<span class="mtext" style:border-left-color={b.color ? `var(--mark-${b.color})` : undefined}>{b.text}</span>
									<span class="mmeta">{msgNo.has(b.messageId) ? `#${msgNo.get(b.messageId)}` : $_("chatPanel.deletedMsg")}{swipeLabel(b) ? ` · ${swipeLabel(b)}` : ""} · {new Date(b.createdAt).toLocaleDateString()}</span>
								</button>
								{#if oncard}<IconButton label={$_("chatPanel.makeCardAria")} size="sm" onclick={() => oncard(b)}><IdCard /></IconButton>{/if}
								<IconButton label={$_("chatPanel.removeMarkAria")} size="sm" onclick={() => bookmarks.remove(conv, b.id)}><X /></IconButton>
							</li>
						{:else}
							<li class="none"><Bookmark /><br />{$_("chatPanel.noMarksHint")}</li>
						{/each}
					</ol>
				{/snippet}
			</ChatTocTab>
		</div>
	{:else if panel.tab === "memory"}
		<div class="panel-body">
			{#if !plugins.on("memory")}
				<p class="faint">{$_("chatPanel.memoryDisabledHint")}</p>
			{:else if pluginSetting.value?.memory?.mode === "advanced"}
				<MemorySummaryCard
					{conv}
					onopen={(cid, mid) => onopen(cid, mid)}
					onchanged={() => (storyRuns++, mgVersion++)}
					onaddnote={notesOn ? () => aiNotesCard?.openAdd() : undefined}
					onopenboard={() => memoryGraphList?.openBoard()}
				/>
				{#if pluginSetting.value?.memory?.profileUpdate}
					<hr />
					<ConversationProfileCard {conv} reloadKey={storyRuns} />
				{/if}
				{#if notesOn}
					<hr />
					<AiNotesCard bind:this={aiNotesCard} {conv} reloadKey={msgUsageStamp} onopen={(cid, mid) => onopen(cid, mid)} hideAdd />
				{/if}
				<hr />
				<MemoryGraphList
					bind:this={memoryGraphList}
					{conv}
					focusNodeId={focusedMemoryNodeId}
					reloadKey={storyRuns}
					onmutated={() => mgVersion++}
					onopen={(cid, mid) => onopen(cid, mid)}
					onsearch={() => (memSearchOpen = true)}
				/>
				<Dialog bind:open={memSearchOpen} title={$_("chatPanel.memorySearchHeading")} size="lg">
					<div class="mem-actions"><MemoryIndex conversationId={conv.id} /></div>
					<MemorySearch
						conversationId={conv.id}
						onopen={(h) => {
							memSearchOpen = false;
							onopen(conv.id, h.firstMessageId);
						}}
					/>
				</Dialog>
			{:else if pluginSetting.value}
				<SummaryPanel {conv} memo={memoText} />
				{#if pluginSetting.value.memory?.profileUpdate}
					<hr />
					<ConversationProfileCard {conv} />
				{/if}
				{#if pluginSetting.value.memory?.aiNotes && !(conv.mode === "phone" && conv.hostConversationId)}
					<hr />
					<AiNotesCard {conv} reloadKey={msgUsageStamp} onopen={(cid, mid) => onopen(cid, mid)} />
				{/if}
			{/if}
		</div>
	{:else if panel.tab === "context"}
		<div class="panel-body preset-edit">
			<section>
				<h4 class="h-row">
					<span>{$_("chatPanel.contextHeading")}{#if phoneLinkNote}<HelpTip text={phoneLinkNote} />{/if}</span>
					<!-- 보낼 프롬프트 미리보기 (5-O-1): 입력칸 글까지 넣어 조립, AI 호출 없음 -->
					<IconButton size="sm" label={$_("chatPanel.previewPromptAria")} onclick={() => void openPreview()}><FileSearch /></IconButton>
				</h4>
				<ContextMeter {usage} model={activeModel} apiFormat={effectiveApi?.formatType ?? null} baseUrl={effectiveApi?.baseUrl ?? null} price={modelPrice} {draftTokens} onopenhit={(id, messageId) => onopen(id, messageId)} onopennode={jumpToMemoryNode} onopenmemory={() => (panel.tab = "memory")} />
			</section>
			<section>
				<h4>{$_("chatPanel.presetHeading")} <span class="faint">{conv.promptPresetId ? $_("chatPanel.presetConvPicked") : $_("chatPanel.presetDefaultPicked")}</span></h4>
				<SearchSelect value={shownPreset ?? DEFAULT} options={presetOptions} label={$_("chatPanel.presetConvAria")} onchange={(v) => void pickPreset(v)} />
			</section>
			<PresetInline presetId={activePresetId} onsaved={loadUsage} model={conv.model || effectiveApi?.model || null} />
		</div>
	{:else}
		<div class="panel-body">
			<section>
				<h4>{$_("chatPanel.thisConvHeading")}</h4>
				<div class="row">
					<span>API</span>
					<div class="with-btn">
						<SearchSelect value={effectiveApi?.id ?? DEFAULT} options={effectiveApi ? apiOptions.slice(1) : apiOptions} label={$_("chatPanel.apiConvAria")} onchange={(v) => pickApi(v)} />
						<IconButton label={$_("chatPanel.openApiSettingsAria")} size="sm" onclick={() => nav.go({ page: "settings", tab: "api" })}><Plus /></IconButton>
						<OptionLock locked={lockedApi} from={$_("chatPanel.fromGlobal")} disabled={!lockedApi && !effectiveApi} onclick={toggleApi} />
					</div>
				</div>
				<div class="row">
					<span>{$_("chatPanel.modelLabel")}</span>
					<div class="with-btn">
						<ModelPicker profile={effectiveApi} value={shownModel} onchange={pickModel} {effort} oneffort={pickEffort} label={$_("chatPanel.modelConvAria")} />
						<OptionLock locked={lockedModel} from={$_("chatPanel.fromGlobal")} disabled={!lockedModel && !shownModel} onclick={toggleModel} />
					</div>
				</div>
				<div class="row">
					<span>{$_("chatPanel.presetHeading")}</span>
					<div class="with-btn">
						<SearchSelect value={shownPreset ?? DEFAULT} options={shownPreset ? presetOptions.slice(1) : presetOptions} label={$_("chatPanel.presetHeading")} onchange={(v) => void pickPreset(v)} />
						<IconButton label={`${$_("chatPanel.quickEditPresetAria")}${usage?.presetName ? ` (${usage.presetName})` : ""}`} size="sm" onclick={() => (panel.tab = "context")}><Pencil /></IconButton>
						<OptionLock locked={lockedPreset} from={presetFrom} disabled={!lockedPreset && !shownPreset} onclick={togglePreset} />
					</div>
				</div>
				<div class="row">
					{#if me}
						<span>{me.label}</span>
						<ProfilePicker label={$_("chatPanel.changeMeAria", { values: { label: me.label } })} options={me.options} value={me.value} hint={me.hint} onchange={me.onchange} />
					{:else}
						<span>{$_("chatPanel.personaLabel")}</span>
						<div class="with-btn">
							<ProfilePicker label={$_("chatPanel.changePersonaAria")} options={personaOptions} value={persona?.id} onchange={(id) => void pickPersona(id)} onmanage={() => nav.go({ page: "persona" })} manageLabel={$_("chatPanel.managePersonaLabel")} />
							<IconButton label={$_("chatPanel.managePersonaLabel")} size="sm" onclick={() => nav.go({ page: "persona" })}><UserCog /></IconButton>
							<OptionLock locked={lockedPersona} from={personaFrom} onclick={togglePersona} />
						</div>
					{/if}
				</div>
			</section>
			<hr />
			<section>
				<h4>{$_("chatPanel.wiHeading")}</h4>
				<div class="wi">
					<span>{character?.name ?? $_("chatPanel.charFallback")} <small>{$_("chatPanel.wiCharHint")}</small></span>
					<BookPicker label={$_("chatPanel.wiCharAria")} value={character?.worldInfoIds ?? []} onchange={(ids) => library.setCharacterWorldInfo(conv.characterId, ids)} />
				</div>
				<div class="wi">
					<span>{$_("chatPanel.wiConvLabel")} <small>{$_("chatPanel.wiConvHint")}</small></span>
					<BookPicker label={$_("chatPanel.wiConvAria")} value={conv.worldInfoIds} onchange={(ids) => library.setWorldInfo(conv.id, ids)} />
				</div>
			</section>
			<hr />
			<NotesPanel {conv} bare />
			<hr />
			<section>
				<h4>{$_("chatPanel.regexHeading")} <span class="faint">{$_("chatPanel.regexAppliedCount", { values: { count: applied.filter((s) => s.enabled).length } })}</span></h4>
				{#each groups as g (g.scope)}
					<details class="rx-group" open>
						<summary class="rx-scope">
							<ChevronRight class="caret" />
							<b>{scopeName[g.scope]}</b>
							<small>{g.list.filter((s) => s.enabled).length}/{g.list.length}</small>
						</summary>
						<ul class="rx">
							{#each g.list as s, i (s.id)}
								{@const sort = sorters[g.scope]}
								<li {...sort.item(i)} class:dragging={sort.from === i} class:over={sort.over === i && sort.from !== i}>
									<span class="grip" aria-hidden="true" {...sort.handle(i)}><GripVertical /></span>
									<Switch checked={s.enabled} label={s.name} onchange={(v) => toggleScript(s, v)} />
									<div class="rx-acts">
										<IconButton label={$_("chatPanel.editItemAria", { values: { name: s.name } })} size="sm" onclick={() => regexEditor?.startEdit(s)}><Pencil /></IconButton>
										<IconButton label={$_("chatPanel.deleteItemAria", { values: { name: s.name } })} size="sm" variant="danger" onclick={() => removeScript(s)}><Trash2 /></IconButton>
									</div>
								</li>
							{/each}
						</ul>
					</details>
				{:else}
					<p class="none small">{$_("chatPanel.noRegexHint")}</p>
				{/each}
				<Button size="sm" variant="ghost" onclick={() => regexEditor?.startNew({ scope: "character", scopeId: conv.characterId })}>{#snippet icon()}<Plus />{/snippet}{$_("chatPanel.addCharRegexBtn")}</Button>
				<RegexEditDialog bind:this={regexEditor} sortOrder={applied.length * 10} onsaved={onRegexSaved} />
			</section>
			<hr />
			<section>
				<h4>{$_("chatPanel.exportHeading")}</h4>
				<ExportButton {conv} />
			</section>
			<hr />
			<section>
				<Button block variant="danger" onclick={() => convActions.remove(conv)}>
					{#snippet icon()}<Trash2 />{/snippet}
					{$_("chatPanel.deleteConvBtn")}
				</Button>
			</section>
		</div>
	{/if}

<SentPromptDialog prompt={previewPrompt} preview onclose={() => (previewPrompt = null)} />

<style>
	.wi {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-sm);
	}
	.wi small {
		margin-left: 4px;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.status-pin {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		padding-bottom: var(--space-3);
		border-bottom: 1px solid var(--border);
	}
	.status-pin h4 {
		margin: 0;
		font-size: var(--text-sm);
	}
	.status-title {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.status-regex-picker {
		position: absolute;
		top: 36px;
		right: 0;
		z-index: var(--z-popover);
		width: min(340px, 100%);
		padding: var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		box-shadow: var(--shadow-lg);
	}
	.status-regex-search {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: 0 var(--space-2);
		border: 1px solid var(--border);
		border-radius: var(--radius-sm);
		color: var(--text-muted);
	}
	.status-regex-search :global(svg) {
		flex: none;
		width: 16px;
		height: 16px;
	}
	.status-regex-search input {
		width: 100%;
		min-width: 0;
		padding: var(--space-2) 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text);
		font: inherit;
	}
	.status-regex-options {
		max-height: min(280px, 40vh);
		margin-top: var(--space-1);
		overflow-y: auto;
		overscroll-behavior: contain;
	}
	.status-regex-options button {
		display: block;
		width: 100%;
		padding: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text);
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.status-regex-options button:hover,
	.status-regex-options button:focus-visible {
		background: var(--surface-hover);
	}
	.status-regex-options p {
		margin: 0;
		padding: var(--space-2);
		color: var(--text-muted);
		font-size: var(--text-sm);
	}
	.sticker-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-1);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.sticker-list li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
	}
	.sticker-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		font-size: var(--text-sm);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.with-btn {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
		overflow: clip;
		overflow-clip-margin: 6px;
	}
	.with-btn > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	hr {
		width: 100%;
		margin: 0;
		border: none;
		border-top: 1px solid var(--border);
	}
	/* 좁은 패널: 설정 화면용 줄을 세로로 */
	.preset-edit :global(.sliders) {
		grid-template-columns: minmax(0, 1fr);
	}
	.preset-edit :global(.row:not(.stacked)) {
		flex-wrap: wrap;
		gap: var(--space-2);
	}
	.link-note {
		margin: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: color-mix(in oklab, var(--accent) 8%, transparent);
		color: var(--text-muted);
		font-size: var(--text-sm);
		line-height: 1.5;
	}
	.panel-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-3) var(--space-4) var(--space-4);
		overflow: auto;
	}
	.mem-actions {
		margin: var(--space-2) 0;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h4 {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
		letter-spacing: 0.04em;
		display: flex;
		justify-content: space-between;
	}
	.row {
		display: grid;
		grid-template-columns: 64px minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.rx-group {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
	}
	.rx-scope {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 8px;
		font-size: var(--text-xs);
		color: var(--text);
		background: var(--surface-2);
		cursor: pointer;
		list-style: none;
		user-select: none;
	}
	.rx-scope:focus-visible {
		outline-offset: -2px;
	}
	.rx-scope::-webkit-details-marker {
		display: none;
	}
	.rx-scope:hover {
		background: var(--surface-hover);
	}
	.rx-scope :global(.caret) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-muted);
		transition: transform var(--duration-fast) var(--ease);
	}
	.rx-group[open] > .rx-scope :global(.caret) {
		transform: rotate(90deg);
	}
	.rx-scope b {
		flex: 1;
		font-size: var(--text-xs);
	}
	.rx-scope small {
		color: var(--text-faint);
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
	}
	.rx {
		list-style: none;
		margin: 0;
		padding: 4px;
		border-top: 1px solid var(--border);
	}
	.rx li {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 2px 4px 2px 2px;
		border-radius: var(--radius-sm);
		cursor: grab;
	}
	.rx li:hover {
		background: var(--surface-hover);
	}
	.rx li :global(.switch-row),
	.rx li > :global(.switch) {
		flex: 1;
		min-width: 0;
	}
	.rx-acts {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 1px;
	}
	.rx-acts :global(.icon-btn) {
		width: 24px;
		height: 24px;
	}
	.rx-acts :global(.icon-btn svg) {
		width: 13px;
		height: 13px;
	}
	.rx li.dragging {
		opacity: 0.4;
	}
	.rx li.over {
		box-shadow: inset 0 2px 0 var(--accent);
	}
	.rx .grip {
		display: grid;
		color: var(--text-faint);
	}
	.rx .grip :global(svg) {
		width: 14px;
		height: 14px;
	}
	/* 지금 보는 스와이프의 북마크가 아님 */
	.dim {
		opacity: 0.45;
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.marks {
		list-style: none;
		margin: 0;
		padding: var(--space-2);
		overflow: auto;
	}
	.marks li:not(.none) {
		display: flex;
		align-items: flex-start;
		gap: 2px;
		border-radius: var(--radius-md);
	}
	.marks li:not(.none):hover {
		background: var(--surface-hover);
	}
	.mark {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		padding: var(--space-2);
		border: none;
		background: transparent;
		text-align: left;
		cursor: pointer;
	}
	.mark:disabled {
		cursor: default;
	}
	.mtext {
		font-size: var(--text-sm);
		line-height: 1.5;
		border-left: 2px solid var(--accent);
		padding-left: var(--space-2);
		display: -webkit-box;
		-webkit-line-clamp: 4;
		line-clamp: 4;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	.mmeta {
		font-size: var(--text-xs);
		color: var(--text-faint);
		padding-left: calc(var(--space-2) + 2px);
	}
	.none.small {
		padding: 0;
		text-align: left;
	}
	.h-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.toc-wrap {
		display: flex;
		flex-direction: column;
		min-height: 0;
		height: 100%;
	}
	.sched-batch-bar {
		display: flex;
	}
	.sched-list {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.sched-item {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
	}
	.sched-item.open {
		border-color: var(--border-strong);
	}
	.sched-item-head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		padding: var(--space-2) var(--space-3);
		border: none;
		border-radius: var(--radius-md);
		background: transparent;
		color: inherit;
		font: inherit;
		text-align: left;
		cursor: pointer;
	}
	.sched-item-head:hover {
		background: var(--surface-hover);
	}
	.sched-item-head > :global(svg) {
		flex: none;
		width: 15px;
		height: 15px;
		color: var(--text-muted);
	}
	.sched-item-info {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		flex: 1;
	}
	.sched-item-name {
		font-size: var(--text-sm);
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.sched-scope {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.sched-item-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--border);
	}
</style>
