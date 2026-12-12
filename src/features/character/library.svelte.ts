import { operation } from "$app/operation";
// 캐릭터·대화·폴더와 대화 설정에 쓰는 목록(페르소나·프리셋·API). 화면들이 같이 쓴다.
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { localizeImportWarning } from "$lib/utils/backendI18n";
import { jobs } from "$shared/stores/jobs.svelte";
import { trashedToast } from "$shared/trash";
import type {
	ApiProfiles,
	CharacterImage_Serialize as CharacterImage,
	Character_Serialize as Character,
	ConversationFolder,
	Conversation_Serialize as Conversation,
	ImportConflictMode,
	Persona_Serialize as Persona,
	PromptPresets_Serialize as Preset,
	VarDef_Serialize as VarDef,
} from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { resolveSillyTavernConflict, type ImportConflictBatch } from "$shared/importConflict";
import { regexVersion } from "$shared/stores/regexVersion.svelte";
import { toasts } from "$shared/stores/toast.svelte";
import { logs } from "$shared/stores/log.svelte";
import { resolveVersionItems } from "./cgVariants";
import { presetMacros } from "./presetMacros.svelte";

const tr = (key: string, values?: Record<string, string | number>) => get(_)(key, values ? { values } : undefined);

export type { Character, CharacterImage, Conversation, ConversationFolder, Persona, Preset, ApiProfiles, VarDef };

/** 목록에 보일 대화 시각: 마지막 메시지 시각 (가져온 대화도 원래 대화 시각으로). 메시지가 없으면 수정 시각 */
// ---- 목록 캐시 (이 기기 브라우저 저장소, 보여 주기만 — 곧 새로 읽은 값으로 바뀐다) ----
const LIST_CACHE = "sc.library.list";
const LIST_CACHE_MAX = 2_000_000;
function readListCache(): { characters: Character[]; conversations: Conversation[] } | null {
	try {
		const v = JSON.parse(localStorage.getItem(LIST_CACHE) ?? "null");
		return v && Array.isArray(v.characters) && Array.isArray(v.conversations) ? v : null;
	} catch {
		return null;
	}
}
function writeListCache(characters: Character[], conversations: Conversation[]) {
	try {
		// 목록에 필요 없는 큰 칸(대화 meta·캐릭터 설명)은 빼고, 그래도 크면 남기지 않는다
		const slim = {
			characters: characters.map((c) => ({ ...c, description: "", exampleDialogue: null, firstMessage: null, alternateDescriptions: [], alternateFirstMessage: [] })),
			conversations: conversations.map((c) => ({ ...c, meta: null })),
		};
		const text = JSON.stringify(slim);
		if (text.length > LIST_CACHE_MAX) localStorage.removeItem(LIST_CACHE);
		else localStorage.setItem(LIST_CACHE, text);
	} catch {
		/* 저장소를 못 쓰면 캐시 없이 */
	}
}

export const lastAt = (c: Pick<Conversation, "lastMessageAt" | "updatedAt">) => c.lastMessageAt ?? c.updatedAt;

const src = { source: "character" };

class Library {
	characters = $state<Character[]>([]);
	conversations = $state<Conversation[]>([]);
	folders = $state<ConversationFolder[]>([]);
	personas = $state<Persona[]>([]);
	presets = $state<Preset[]>([]);
	apis = $state<ApiProfiles[]>([]);
	/** 캐릭터별 이미지 에셋 */
	images = $state<Record<string, CharacterImage[]>>({});
	loaded = $state(false);
	private foldersLoaded = new Set<string>();

	async load() {
		// 처음 열 때: 지난번 목록을 먼저 보여 주고 뒤에서 새로 읽는다 (대화가 많으면 읽는 데 시간이 걸림, 5-E-8)
		if (!this.loaded) {
			const cached = readListCache();
			if (cached) {
				Object.assign(this, cached);
				this.loaded = true;
			}
		}
		const [characters, conversations, personas, presets, apis, conv] = await Promise.all([
			call(commands.getAllCharacters(), src),
			call(commands.getAllConversations(), src),
			call(commands.getAllPersonas(), { ...src, silent: true }).catch(() => []),
			call(commands.listPromptPresets(), { ...src, silent: true }).catch(() => []),
			call(commands.getAllApiProfile(), { ...src, silent: true }).catch(() => []),
			call(commands.getConvSettings(), { ...src, silent: true }).catch(() => null),
		]);
		Object.assign(this, { characters, conversations, personas, presets, apis });
		this.defaultPersonaId = conv?.defaultPersonaId ?? null;
		this.loaded = true;
		writeListCache(characters, conversations);
	}

	/** API 프로필 목록만 최신 상태(연결 확인 여부 등)로 다시 읽는다 */
	async refreshApis() {
		const apis = await call(commands.getAllApiProfile(), { ...src, silent: true }).catch(() => null);
		if (apis) this.apis = apis;
	}

	// id로 찾기: 목록이 바뀔 때 한 번 만든 색인 — 대화마다 캐릭터를 찾는 목록(사이드바 등)이 대화 수 × 캐릭터 수가 되지 않게 (1-K-4, Q7)
	private charById = $derived(new Map(this.characters.map((c) => [c.id, c])));
	private convById = $derived(new Map(this.conversations.map((c) => [c.id, c])));
	private personaById = $derived(new Map(this.personas.map((p) => [p.id, p])));
	/** 이름으로 찾기 (같은 이름이면 앞의 것) — 다인봇 말한 사람 그림 (5-F-2-4) */
	private charByName = $derived(new Map([...this.characters].reverse().map((c) => [c.name, c])));
	characterByName(name: string) {
		return this.charByName.get(name);
	}
	character(id: string | null | undefined) {
		return id ? this.charById.get(id) : undefined;
	}
	conversation(id: string | null | undefined) {
		return id ? this.convById.get(id) : undefined;
	}
	persona(id: string | null | undefined) {
		return id ? this.personaById.get(id) : undefined;
	}
	/** 전역 기본 페르소나 (사이드바에서 고름, ADR-028) */
	defaultPersonaId = $state<string | null>(null);
	/** 대화에 고정한 페르소나가 없으면 전역 기본값을 쓴다. */
	convPersonaId(c: Pick<Conversation, "personaId"> | null | undefined): string {
		return c?.personaId || this.defaultPersonaId || "default";
	}
	/** 사이드바에서 유저 프로필 고르기 = 언제나 전역 (자물쇠를 건 대화는 그대로) */
	async setDefaultPersona(id: string) {
		await call(commands.setSystemDefaultPersona(id), src);
		this.defaultPersonaId = id;
	}
	/** 최근 활동 순 (폰 대화는 폰 화면에서만 보임) */
	/** 캐릭터별 일반 대화(최근 순). 목록이 바뀔 때 한 번만 만든다 — 캐릭터 목록 정렬이 캐릭터마다 부르므로 (1-K-3, Q7) */
	private convIndex = $derived.by(() => {
		const out = new Map<string, Conversation[]>();
		for (const c of this.conversations) {
			if (c.mode === "phone") continue;
			const list = out.get(c.characterId);
			if (list) list.push(c);
			else out.set(c.characterId, [c]);
		}
		for (const list of out.values()) list.sort((a, b) => lastAt(b) - lastAt(a));
		return out;
	});
	/** 읽기 전용 (고치려면 복사해서) */
	convsOf(charId: string): readonly Conversation[] {
		return this.convIndex.get(charId) ?? [];
	}
	foldersOf(charId: string) {
		return this.folders.filter((f) => f.characterId === charId);
	}

	// ---- 대화 ----
	/** 받은 대화를 목록에 넣거나 바꿔 끼움 */
	put(conv: Conversation) {
		const i = this.conversations.findIndex((c) => c.id === conv.id);
		if (i >= 0) this.conversations[i] = conv;
		else this.conversations.unshift(conv);
	}
	private patch(id: string, p: Partial<Conversation>) {
		const c = this.conversation(id);
		if (c) Object.assign(c, p);
	}
	/** 메시지 개수·마지막 활동이 바뀐 뒤 다시 읽기 */
	async refresh(id: string) {
		const conv = await call(commands.getConversation(id), { ...src, silent: true }).catch(() => null);
		if (conv) this.put(conv);
	}

	/** New conversations start with the character's persona when one is set; existing conversations stay unchanged. */
	async createConversation(charId: string, personaId = ""): Promise<Conversation> {
		const ch = this.character(charId);
		if (!ch) throw new Error(tr("chatExtra.characterNotFound"));
		const n = this.convsOf(charId).length + 1;
		// 새 대화에만 캐릭터 기본 페르소나를 초기 선택으로 저장한다.
		const initialPersonaId = personaId || ch.defaultPersonaId || "";
		const conv = await call(
			commands.createConversation({ title: tr("chatExtra.newChatTitle", { name: ch.name, n }), characterId: charId, personaId: initialPersonaId, worldInfoIds: [], mode: "chat" }),
			src,
		);
		const greetings = [ch.firstMessage, ...ch.alternateFirstMessage].filter((g): g is string => !!g?.trim());
		if (greetings.length) {
			const at = Date.now();
			await call(
				commands.appendMessage({
					conversationId: conv.id,
					seq: 1,
					role: "assistant",
					name: ch.name,
					content: greetings[0],
					characterId: ch.id,
					meta: {
						sender: { type: "assistant", name: ch.name, id: ch.id },
						...(greetings.length > 1
							? { swipes: greetings.map((g) => ({ content: g, meta: {}, createdAt: at, updatedAt: at })), swipeId: 0 }
							: {}),
					},
				}),
				src,
			);
		}
		await this.refresh(conv.id);
		return this.conversation(conv.id) ?? conv;
	}

	/** 폰 대화: 페르소나(폰 주인)와 캐릭터 한 쌍에 하나. 첫 인사 없이 빈 대화로 시작 */
	/** 페르소나 폰에서 이 캐릭터와의 대화 (캐릭터 폰 대화(meta.phone)·대화방 폰은 빼고) */
	findPhoneConversation(personaId: string, charId: string): Conversation | undefined {
		return this.conversations.find((c) => c.mode === "phone" && !c.hostConversationId && c.personaId === personaId && c.characterId === charId && !(c.meta as { phone?: unknown } | null)?.phone);
	}
	async phoneConversation(personaId: string, charId: string): Promise<Conversation> {
		const found = this.findPhoneConversation(personaId, charId);
		if (found) return found;
		const ch = this.character(charId);
		const conv = await call(
			commands.createConversation({ title: ch?.name ?? tr("chatExtra.phoneChatDefaultTitle"), characterId: charId, personaId, worldInfoIds: [], mode: "phone" }),
			src,
		);
		this.put(conv);
		return conv;
	}

	/** 대화 meta에 키를 합침 (값이 null이면 지움) */
	/** 캐릭터에 붙은 로어북 바꾸기 (나머지 캐릭터 정보는 그대로) */
	async setCharacterWorldInfo(charId: string, bookIds: string[]) {
		const c = this.character(charId);
		if (!c) return;
		const { id: _id, messageCount: _m, createdAt: _c, updatedAt: _u, ...rest } = c;
		void _id;
		void _m;
		void _c;
		void _u;
		const saved = await call(commands.updateCharacter(charId, { ...rest, worldInfoIds: bookIds }), src);
		const i = this.characters.findIndex((x) => x.id === charId);
		if (i >= 0) this.characters[i] = saved;
	}

	/** 대화에 직접 붙인 로어북 (캐릭터·페르소나의 책과 별개) */
	async setWorldInfo(id: string, bookIds: string[]) {
		const conv = await call(commands.setConversationWorldinfo(id, bookIds), src);
		this.put(conv);
		return conv;
	}

	/** 대화 커버 그림 (M50-7): 경로를 주면 복사해 붙이고, null이면 지움 */
	async setCover(id: string, path: string | null) {
		const conv = await call(commands.setConversationCover(id, path), src);
		this.put(conv);
		return conv;
	}

	async patchMeta(id: string, patch: Record<string, unknown>) {
		const conv = await call(commands.patchConversationMeta(id, patch as never), src);
		this.put(conv);
		return conv;
	}

	async rename(id: string, title: string) {
		const t = title.trim();
		const c = this.conversation(id);
		if (!t || !c || c.title === t) return;
		await call(commands.renameConversation(id, t), src);
		this.patch(id, { title: t });
	}
	async togglePin(id: string) {
		const c = this.conversation(id);
		if (!c) return;
		await call(commands.setConversationPinned(id, !c.pinned), src);
		this.patch(id, { pinned: !c.pinned });
	}
	async setReadMode(id: string, on: boolean) {
		await call(commands.setConversationReadMode(id, on), src);
		this.patch(id, { readMode: on });
	}
	async move(id: string, folderId: string | null) {
		await call(commands.moveConversation(id, folderId), src);
		this.patch(id, { folderId });
	}
	/** 분기에서 함께 생긴 호스트와 폰만 반영한다. 이미 성공한 분기를 목록 오류로 다시 만들지 않는다. */
	private async addTimeline(conv: Conversation) {
		this.put(conv);
		if (conv.mode === "phone" && !conv.hostConversationId) return;
		const hostId = conv.hostConversationId ?? conv.id;
		const list = await call(commands.getAllConversations(), { ...src, silent: true }).catch(() => null);
		if (!list) {
			if (conv.hostConversationId) await this.refresh(hostId);
			return;
		}
		const rooms = list.filter(c => (c.id === hostId || c.hostConversationId === hostId) && !this.conversation(c.id));
		this.conversations.unshift(...rooms);
		writeListCache(this.characters, this.conversations);
	}
	async duplicate(id: string) {
		const conv = await call(commands.duplicateConversation(id), src);
		await this.addTimeline(conv);
		toasts.success(tr("chatExtra.duplicatedToast"));
		return conv;
	}
	async branch(id: string, messageId: string) {
		const conv = await operation(["branch", id, messageId], key => call(commands.branchConversation(id, messageId, key), src));
		await this.addTimeline(conv);
		return conv;
	}
	/** 휴지통으로 (2-A-3). "되돌리기" 알림을 띄운다 */
	async remove(id: string) {
		const item = await jobs.run(this.conversation(id)?.title || tr("chatExtra.convFallback"), () => call(commands.deleteConversation(id), src), { group: tr("chatExtra.deleteConvGroup") });
		if (!item) return;
		this.conversations = this.conversations.filter((c) => c.id !== id);
		trashedToast(item, () => this.load());
	}
	async setOptions(id: string, o: { personaId: string; promptPresetId: string | null; apiProfileId: string | null; model?: string | null }) {
		this.put(await call(commands.setConversationOptions(id, { ...o, model: o.model ?? null }), src));
	}
	async setImagesEnabled(id: string, enabled: boolean) {
		await call(commands.setConversationImagesEnabled(id, enabled), src);
		this.patch(id, { imagesEnabled: enabled });
	}

	// ---- 폴더 ----
	async loadFolders(charId: string, force = false) {
		if (!force && this.foldersLoaded.has(charId)) return;
		const list = await call(commands.listConversationFolders(charId), src);
		this.folders = [...this.folders.filter((f) => f.characterId !== charId), ...list];
		this.foldersLoaded.add(charId);
	}
	async createFolder(charId: string, name: string) {
		if (!name.trim()) return null;
		const f = await call(commands.createConversationFolder(charId, name.trim()), src);
		this.folders.push(f);
		return f;
	}
	async renameFolder(id: string, name: string) {
		const f = this.folders.find((f) => f.id === id);
		if (!f || !name.trim() || f.name === name.trim()) return;
		await call(commands.renameConversationFolder(id, name.trim()), src);
		f.name = name.trim();
	}
	/** 폴더만 지우고 대화는 폴더 밖으로 */
	async removeFolder(id: string) {
		const name = this.folders.find((f) => f.id === id)?.name ?? tr("chatExtra.folderFallback");
		if ((await jobs.run(name, () => call(commands.deleteConversationFolder(id), src), { group: tr("chatExtra.deleteFolderGroup") })) === undefined) return;
		this.folders = this.folders.filter((f) => f.id !== id);
		for (const c of this.conversations) if (c.folderId === id) c.folderId = null;
	}

	// ---- 변수 정의 (5-F-4-3, ADR-029): 캐릭터마다. 상태창·변수 플러그인이 켜졌을 때만 읽는다 ----
	varDefs = $state<Record<string, VarDef[]>>({});
	async loadVarDefs(charId: string) {
		this.varDefs[charId] = await call(commands.getCharacterVarDefs(charId), { ...src, silent: true }).catch(() => []);
		return this.varDefs[charId];
	}
	async setVarDefs(charId: string, defs: VarDef[]) {
		this.varDefs[charId] = await call(commands.setCharacterVarDefs(charId, defs), src);
		return this.varDefs[charId];
	}

	/** 캐릭터의 상태창 틀 (5-F-4-5). 없으면 null */
	statusTemplates = $state<Record<string, string | null>>({});
	async loadStatusTemplate(charId: string) {
		this.statusTemplates[charId] = await call(commands.getCharacterStatusTemplate(charId), { ...src, silent: true }).catch(() => null);
		return this.statusTemplates[charId];
	}
	async setStatusTemplate(charId: string, template: string | null) {
		await call(commands.setCharacterStatusTemplate(charId, template?.trim() ? template : null), src);
		this.statusTemplates[charId] = template?.trim() ? template : null;
	}

	// ---- 캐릭터 에셋 에셋 ----
	/** 캐릭터가 쓸 에셋 판 (null = 전체, 5-E-21) */
	assetVersion = $state<Record<string, string | null>>({});
	async loadImages(charId: string) {
		const [imgs, version] = await Promise.all([
			call(commands.listCharacterImages(charId), { ...src, silent: true }).catch(() => []),
			call(commands.getCharacterAssetVersion(charId), { ...src, silent: true }).catch(() => null),
		]);
		this.images[charId] = imgs;
		this.assetVersion[charId] = version;
	}
	async setAssetVersion(charId: string, version: string | null) {
		await call(commands.setCharacterAssetVersion(charId, version), src);
		this.assetVersion[charId] = version;
	}
	/** 대화에 쓰는 그림: 미선택 시 기본(루트 폴더), 버전을 고르면 선택 폴더 우선 + 없는 키워드는 기본 폴더 에셋으로 폴백 */
	imagesInUse(charId: string, group = false) {
		return resolveVersionItems(this.images[charId] ?? [], this.assetVersion[charId], group);
	}
	async addImages(charId: string, paths: string[]) {
		if (!paths.length) return;
		await jobs.run(tr("chatExtra.imagesCount", { count: paths.length }), () => call(commands.addCharacterImages(charId, paths), src), { group: tr("chatExtra.uploadAssetsGroup") });
		await this.loadImages(charId);
	}
	async updateImage(img: CharacterImage, p: Partial<Pick<CharacterImage, "key" | "enabled" | "sortOrder" | "folder">>) {
		const next = { key: img.key, enabled: img.enabled, sortOrder: img.sortOrder, folder: img.folder, ...p };
		const saved = await call(commands.updateCharacterImage(img.id, next), src);
		const list = this.images[img.characterId] ?? [];
		const i = list.findIndex((x) => x.id === img.id);
		if (i >= 0) list[i] = saved;
	}
	/** ZIP 안의 그림을 한꺼번에 (파일 이름이 키, 같은 키는 덮어씀) */
	async addImagesZip(charId: string, zipPath: string) {
		const added = await jobs.run(zipPath.split(/[\\/]/).pop() ?? "ZIP", () => call(commands.addCharacterImagesZip(charId, zipPath), src), { group: tr("chatExtra.uploadAssetsGroup") });
		await this.loadImages(charId);
		return added?.length ?? 0;
	}
	async removeImage(img: CharacterImage) {
		if ((await jobs.run(img.key || tr("chatExtra.imageFallback"), () => call(commands.deleteCharacterImage(img.id), src), { group: tr("chatExtra.deleteAssetsGroup") })) === undefined) return;
		this.images[img.characterId] = (this.images[img.characterId] ?? []).filter((x) => x.id !== img.id);
	}
	/** 이미지 갤러리 등 다른 화면에서 에셋을 삭제했을 때 메모리 캐시(library.images)에서도 즉시 제거한다 */
	dropImagePaths(paths: string[]) {
		if (!paths.length) return;
		const norm = (p: string) => p.replace(/\\/g, "/").toLowerCase();
		const gone = new Set(paths.map(norm));
		const next: Record<string, CharacterImage[]> = {};
		let changed = false;
		for (const [cid, list] of Object.entries(this.images)) {
			const filtered = list.filter((img) => !gone.has(norm(img.path)));
			if (filtered.length !== list.length) changed = true;
			next[cid] = filtered;
		}
		if (changed) this.images = next;
	}

	// ---- 가져오기 ----
	/** SillyTavern 파일(카드·채팅 등). 채팅이면 `characterId`에 붙인다 */
	/** `quiet`: 여러 파일을 차례로 가져올 때 — 파일마다 목록을 다시 읽거나 알리지 않는다 (경고는 로그에만) */
	async importSillyTavern(
		path: string,
		characterId: string | null = null,
		opts: { quiet?: boolean; batch?: ImportConflictBatch; remaining?: number; conflict?: ImportConflictMode } = {},
	) {
		const conflict = opts.conflict ?? (await resolveSillyTavernConflict(path, { characterId, batch: opts.batch, remaining: opts.remaining, source: "library" }));
		if (!conflict) return null;
		const r = await call(commands.importSillytavern(path, null, characterId, null, conflict), src);
		const warnings = r.warnings.map(localizeImportWarning);
		if (r.kind === "preset") presetMacros.forget(r.presetId);
		if (r.kind === "regex" || (r.kind === "character" && r.regexCount > 0) || (r.kind === "preset" && r.regexCount > 0)) {
			regexVersion.bump();
		}
		if (r.kind === "quickReply" || (r.kind === "character" && r.quickReplyCount > 0) || (r.kind === "preset" && r.quickReplyCount > 0)) {
			void import("$features/slash/quickReply.svelte")
				.then(({ quickReplies }) => quickReplies.load(true))
				.catch(() => {});
		}
		if (r.kind === "worldInfo" || (r.kind === "character" && r.worldInfoBookId)) {
			const bid = r.kind === "worldInfo" ? r.book.id : r.worldInfoBookId;
			void import("$features/lorebook/lorebook.svelte")
				.then(async ({ lorebook }) => {
					if (lorebook.loaded) {
						await lorebook.load();
						if (bid && lorebook.entries[bid]) await lorebook.loadEntries(bid, true);
					}
				})
				.catch(() => {});
		}
		if (opts.quiet) {
			for (const w of warnings) logs.add("warn", "import", w);
			return r;
		}
		await this.load();
		if (r.kind === "character") {
			toasts.success(tr("chatExtra.charImportedToast", { name: r.character.name }));
			// 카드에 로어북이 있으면 출연진으로 옮기는 바로가기 (M46)
			const charId = r.character.id;
			if (r.worldInfoBookId)
				toasts.show({
					tone: "info",
					message: tr("cast.cardImportHint"),
					action: {
						label: tr("cast.importOpen"),
						run: () => {
							void Promise.all([import("$features/cast/cast.svelte"), import("$app/nav.svelte")]).then(([{ castImportRequest }, { nav }]) => {
								castImportRequest.characterId = charId;
								nav.go({ page: "character", charId, edit: true });
							});
						},
					},
				}, 10000);
		}
		else if (r.kind === "chat") toasts.success(tr("chatExtra.chatImportedToast", { count: r.messageCount }));
		else if (r.kind === "quickReply") {
			const buttons = r.sets.reduce((n, s) => n + s.items.length, 0);
			toasts.success(tr("settings.quickReplySec.importedToast", { sets: r.sets.length, buttons }));
		} else toasts.success(tr("chatExtra.importedToast"));
		for (const w of warnings) toasts.info(w);
		return r;
	}
}

export const library = new Library();
