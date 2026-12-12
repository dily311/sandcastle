// 폰 화면 상태: 폰 주인(페르소나 또는 캐릭터), 연락처, 대화 미리보기·안 읽음, 화면 설정
// - 페르소나 폰: 내가 페르소나, AI가 연락처 캐릭터 (일반 대화와 같은 구조)
// - 캐릭터 폰: 내가 주인 캐릭터, AI가 연락처(다른 캐릭터나 페르소나). 엿보기로 AI가 두 사람 몫을 다 쓸 수도 있음
//   대화 meta.phone = { owner: {kind, id}, contact: {kind, id} }
import { get } from "svelte/store";
import { parseTransfer } from "./extras";
import { callMeta, type CallTimes } from "./callHistory";
import { incoming } from "./incoming.svelte";
import { arrivedAt, isHiddenReply } from "./life";
import { _ } from "svelte-i18n";
import { lastAt } from "$features/character/library.svelte";
import { gradientCss, gradientOf } from "$shared/ui/backgrounds";
import { fileSrc } from "$shared/ipc/file";
import { splitHtmlBlocks, splitSafeHtml } from "$shared/html/blocks";
import type { Message_Serialize as Message, PhoneContact } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { onEvent } from "$shared/ipc/events";
import { library, type Conversation } from "$features/character/library.svelte";

export type { PhoneContact };
export type Kind = "persona" | "character";
export interface Who {
	kind: Kind;
	id: string;
}

export const WALLPAPERS: Record<string, string> = {
	sea: "linear-gradient(160deg, #9ad3cf 0%, #4f8fa8 55%, #2c4f6b 100%)",
	dusk: "linear-gradient(160deg, #f6c39a 0%, #c9739a 50%, #4b3d74 100%)",
	sand: "linear-gradient(160deg, #f3e3c6 0%, #d8b98a 55%, #8f7356 100%)",
	night: "linear-gradient(160deg, #3b4a6b 0%, #1e2a44 55%, #0f1424 100%)",
	forest: "linear-gradient(160deg, #b9d9a8 0%, #5f8f5a 55%, #2d4a35 100%)",
};

/** 폰 배경 값 → CSS 배경. 예전 이름(sea 등) / "preset:<id>"(공용 그라데이션) / 올린 그림 경로 */
export function wallpaperCss(value: string | null | undefined): string {
	if (!value) return WALLPAPERS.sea;
	if (WALLPAPERS[value]) return WALLPAPERS[value];
	const g = gradientOf(value);
	if (g) return gradientCss(g);
	const url = fileSrc(value);
	return url ? `center / cover no-repeat url("${url.replace(/"/g, "%22")}")` : WALLPAPERS.sea;
}

export interface PhoneProfileData {
	status: string;
	/** 카카오톡 스타일 프로필 배경 이미지 경로 (없으면 기본 그라데이션) */
	coverImage?: string | null;
	/** 카카오톡 스타일 프로필 상단 플로팅 메모 문구 */
	note?: string;
	/** 프로필 뮤직 제목·아티스트 */
	bgmTitle?: string;
	bgmArtist?: string;
	bgmLiked?: boolean;
	updatedAt: number;
}

interface Prefs {
	owner: Who | null;
	display: "mockup" | "full";
	/** 주인별 배경 ("persona:id" → 배경) */
	wallpapers: Record<string, string>;
	/** 대화별 마지막으로 읽은 시각 */
	lastRead: Record<string, number>;
	/** 캐릭터/상대별 SNS 개인 페이지 데이터 ("character:id" 등) */
	profiles: Record<string, PhoneProfileData>;
}
const KEY = "sc.phone";
const src = { source: "phone" };
const ownerKey = (w: Who | null) => (w ? `${w.kind}:${w.id}` : "");

function loadPrefs(): Prefs {
	const base: Prefs = { owner: null, display: "mockup", wallpapers: {}, lastRead: {}, profiles: {} };
	try {
		const raw = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		// 예전 저장값: personaId, 페르소나 id로만 된 배경
		if (raw.personaId && !raw.owner) raw.owner = { kind: "persona", id: raw.personaId };
		if (raw.wallpapers) for (const k of Object.keys(raw.wallpapers)) if (!k.includes(":")) raw.wallpapers[`persona:${k}`] = raw.wallpapers[k];
		return { ...base, ...raw };
	} catch {
		return base;
	}
}

/** 페르소나나 캐릭터 하나의 표시 정보 */
/** 다인봇 태그가 붙은 캐릭터인지 (세계관 설정용이라 연락처에 표시하지 않음) */
export const isMultiBotChar = (c: { tags: string[] } | null | undefined): boolean =>
	!!c?.tags.some((t) => t.trim().includes("다인봇") || /^(multi[- ]?char|group)$/i.test(t.trim())); // i18n-ignore: 사용자 캐릭터 카드 태그 매칭

export function lookup(w: Who | null | undefined) {
	if (!w) return undefined;
	const x = w.kind === "persona" ? library.persona(w.id) : library.character(w.id);
	if (!x) return undefined;
	return { ...w, name: x.name, avatar: x.avatar, avatarFit: x.avatarFit ?? null, color: x.color || null, description: x.description ?? "" };
}

/** 대화의 meta.phone */
export function phoneMeta(c: Conversation): { owner: Who; contact: Who } | null {
	const p = (c.meta as { phone?: { owner?: Who; contact?: Who } } | null)?.phone;
	return p?.owner && p.contact ? { owner: p.owner, contact: p.contact } : null;
}

export interface Preview {
	text: string;
	at: number;
	role: string;
	unread: number;
}

/** 폰 메시지 한 줄 → 말풍선 여러 개 (줄바꿈마다 하나, <cg>키</cg>는 사진) */
/** 말풍선 한 줄: 글 / 캐릭터 에셋(<cg>, text는 키) / HTML 코드 블록 / 그린 사진(text는 파일 경로) */
/** transfer: 송금 카드(5-K-2, text = JSON {amount, memo}) */
/** sticker: 이모티콘(5-K-3, text = "팩/이름") */
/** invite: AI가 채팅방에 사람을 부름 (text = 부른 이름, `<invite>이름</invite>`) */
export type BubbleLine = {
	kind: "text" | "image" | "html" | "photo" | "transfer" | "sticker" | "invite";
	text: string;
	/** html: false면 코드 블록 밖 HTML이라 글쓴이의 JS 없이 / text: true면 줄 안의 태그를 걸러서 그림 (HTML 플러그인) */
	scripts?: false;
	rich?: true;
};

/** `html`: HTML 플러그인이 켜졌으면 코드 블록 밖 HTML도 그린다 (일반 대화의 safeHtml과 같은 규칙) */
export function bubbles(content: string, html = false): BubbleLine[] {
	// ```html``` 블록은 말풍선으로 쪼개지 않고 통째로 하나 (HtmlView로 그림)
	return splitHtmlBlocks(content).flatMap<BubbleLine>((part) => {
		if (part.kind === "html") return [{ kind: "html", text: part.code }];
		if (!html) return textBubbles(part.text, false);
		return splitSafeHtml(part.text).flatMap<BubbleLine>((p) => (p.kind === "html" ? [{ kind: "html", text: p.code, scripts: false }] : textBubbles(p.text, true)));
	});
}

const INLINE_TAG = /<\/?[a-z][\w-]*\b[^>]*>/i;

function textBubbles(content: string, html: boolean): BubbleLine[] {
	return content
		.split(/\n+/)
		.map((l) => l.trim())
		.filter(Boolean)
		.map((l) => {
			const t = parseTransfer(l);
			if (t) return { kind: "transfer" as const, text: JSON.stringify(t) };
			// title="뜻"이 붙을 수 있음 (5-L-1)
			const st = /^<sticker(?:\s+title="[^"]*")?>\s*([^<]+?)\s*<\/sticker>$/i.exec(l);
			if (st) return { kind: "sticker" as const, text: st[1] };
			const inv = /^<invite>\s*([^<]+?)\s*<\/invite>$/i.exec(l);
			if (inv) return { kind: "invite" as const, text: inv[1] };
			// 사용자 삽화 (5-O-4): 한 줄짜리는 사진 말풍선으로
			const il = /^<illust>\s*([^<]+?)\s*<\/illust>$/i.exec(l);
			if (il) return { kind: "photo" as const, text: il[1] };
			const m = /^<cg>\s*([^<]+?)\s*<\/cg>$/i.exec(l);
			if (m) return { kind: "image" as const, text: m[1] };
			const text = l.replace(/<\/?cg>/gi, "");
			return html && INLINE_TAG.test(text) ? { kind: "text" as const, text, rich: true as const } : { kind: "text" as const, text };
		});
}

/** 엿보기 중 받은 글 → (내 쪽인지, 내용) (백엔드 parse_peek와 같은 규칙) */
export function parsePeek(text: string, me: string, other: string): { mine: boolean; text: string }[] {
	const out: { mine: boolean; text: string }[] = [];
	for (const raw of text.split("\n")) {
		const line = raw.trim().replace(/^[-*•]\s*/, "");
		if (!line) continue;
		const m = /^([^:：]+)[:：]\s*(.*)$/.exec(line);
		const name = m?.[1].trim().replace(/^[*"「]+|[*"」]+$/g, "");
		const mine = name === me ? true : name === other ? false : null;
		const last = out.at(-1);
		if (mine !== null && m) {
			if (last && last.mine === mine) last.text += m[2] ? `\n${m[2]}` : "";
			else if (m[2]) out.push({ mine, text: m[2] });
		} else if (last) last.text += `\n${line}`;
		else out.push({ mine: false, text: line });
	}
	return out;
}

/** 즐겨찾기한 채팅방인가 (대화 meta.chatFavorite) */
export const favorite = (c: Conversation) => ((c.meta as { chatFavorite?: boolean } | null)?.chatFavorite ? 1 : 0);
/** 알림을 끈 채팅방인가 (대화 meta.chatMuted) */
export const muted = (c: Conversation) => !!(c.meta as { chatMuted?: boolean } | null)?.chatMuted;

class PhoneState {
	prefs = $state<Prefs>(loadPrefs());
	contacts = $state<PhoneContact[]>([]);
	previews = $state<Record<string, Preview>>({});
	private contactsFor = "";

	private save() {
		try {
			localStorage.setItem(KEY, JSON.stringify(this.prefs));
		} catch {
			/* 저장 못 해도 화면은 동작 */
		}
	}

	private syncing = false;
	/** 다른 창(메신저·대화방 창, 5-I-4)이 고친 폰 설정(주인·읽음 등)을 따라간다. 주인이 바뀌면 목록도 새로 */
	private followOtherWindows() {
		if (this.syncing || typeof window === "undefined") return;
		this.syncing = true;
		window.addEventListener("storage", (e) => {
			if (e.key !== KEY) return;
			const before = ownerKey(this.prefs.owner);
			this.prefs = loadPrefs();
			if (ownerKey(this.prefs.owner) !== before) void Promise.all([this.loadContacts(), this.loadPreviews()]);
			else for (const id of Object.keys(this.previews)) if ((this.prefs.lastRead[id] ?? 0) > 0) void this.refreshUnread(id);
		});
	}
	/** 읽음 시각이 바뀐 대화의 안 읽은 수만 다시 (메시지는 그대로) */
	private refreshUnread(convId: string) {
		const p = this.previews[convId];
		if (p && p.at <= (this.prefs.lastRead[convId] ?? 0)) p.unread = 0;
	}

	private watchingDone = false;
	/** 폰 대화에 새 메시지(선톡 포함)가 도착하면 폰 화면 밖에서도 안 읽음 수를 갱신한다 */
	private watchIncoming() {
		if (this.watchingDone || typeof window === "undefined") return;
		this.watchingDone = true;
		void onEvent<{ conversationId?: string; conversation_id?: string }>("chat:dialogue:done", async (payload) => {
			const convId = payload?.conversationId ?? payload?.conversation_id;
			if (!convId) return;
			await library.refresh(convId).catch(() => {});
			const conv = library.conversation(convId);
			if (conv?.mode === "phone") {
				await this.loadPreviews([conv]);
			}
		});
	}

	/** 폰 주인: 저장한 값 → 시스템 기본 페르소나 → 첫 페르소나 */
	async init() {
		this.followOtherWindows();
		this.watchIncoming();
		if (!library.loaded) await library.load();
		if (!lookup(this.prefs.owner)) {
			const conv = await call(commands.getConvSettings(), { ...src, silent: true }).catch(() => null);
			const id = library.persona(conv?.defaultPersonaId)?.id ?? library.personas[0]?.id;
			this.prefs.owner = id ? { kind: "persona", id } : null;
			this.save();
		}
		await this.loadContacts();
		// 목록은 대화 정보만으로 바로 그릴 수 있다. 미리보기 메시지를 모두 읽을 때까지 진입을 막지 않는다.
		void this.loadPreviews();
	}

	get owner() {
		return lookup(this.prefs.owner);
	}
	get isCharacterPhone() {
		return this.prefs.owner?.kind === "character";
	}
	get wallpaper() {
		return this.prefs.wallpapers[ownerKey(this.prefs.owner)] ?? "sea";
	}
	setWallpaper(id: string) {
		if (!this.prefs.owner) return;
		this.prefs.wallpapers[ownerKey(this.prefs.owner)] = id;
		this.save();
	}
	/** 대화방 폰의 배경화면 (M48-7): 대화방마다, 이 기기에만 */
	roomWallpaper(hostId: string) {
		return this.prefs.wallpapers[`room:${hostId}`] ?? "sea";
	}
	setRoomWallpaper(hostId: string, id: string) {
		this.prefs.wallpapers[`room:${hostId}`] = id;
		this.save();
	}
	setDisplay(d: Prefs["display"]) {
		this.prefs.display = d;
		this.save();
	}
	async switchOwner(w: Who) {
		this.prefs.owner = w;
		this.save();
		await Promise.all([this.loadContacts(), this.loadPreviews()]);
	}

	/** 이 대화의 상대 (연락처) */
	contactOf(c: Conversation): Who | null {
		const m = phoneMeta(c);
		// 단체 채팅방(M68)은 한 사람이 아님 — `roomLook`으로 본다
		if (m) return (m.contact.kind as string) === "group" ? null : m.contact;
		return c.characterId ? { kind: "character", id: c.characterId } : null;
	}

	/** 이 폰의 대화 (최근 순) */
	get chats(): Conversation[] {
		const o = this.prefs.owner;
		if (!o) return [];
		return library.conversations
			.filter((c) => {
				// 대화방 폰(host_conversation_id)은 그 대화방의 폰 탭에서 본다
				if (c.mode !== "phone" || c.hostConversationId) return false;
				const m = phoneMeta(c);
				const mine =
					o.kind === "character"
						? m?.owner.kind === "character" && m.owner.id === o.id
						: m
							? m.owner.kind === "persona" && m.owner.id === o.id && (m.contact.kind as string) === "group"
							: c.personaId === o.id || (!c.personaId && library.convPersonaId(c) === o.id);
				// 상대가 없는 대화(캐릭터·페르소나가 지워짐)도 보인다 — "알 수 없음"으로 대화만 (M52-5)
				return mine;
			})
			// 즐겨찾기(5-J-6) 먼저, 그다음 최근 순
			.sort((a, b) => favorite(b) - favorite(a) || (this.previews[b.id]?.at ?? lastAt(b)) - (this.previews[a.id]?.at ?? lastAt(a)));
	}
	/** 페르소나 폰 주인의 대화방 폰 대화 (대화방 기록, 폰 개편 5단계): 그 페르소나의 방과 페르소나를 저장하지 않은 예전 방
	 *  (쓰는 사람을 따르므로 어느 폰 주인에게나 보인다). 최근 순 */
	get hostedChats(): Conversation[] {
		const o = this.prefs.owner;
		if (o?.kind !== "persona") return [];
		return library.conversations
			.filter((c) => c.mode === "phone" && !!c.hostConversationId && !!library.conversation(c.hostConversationId) && (!c.personaId || c.personaId === o.id))
			.sort((a, b) => (this.previews[b.id]?.at ?? lastAt(b)) - (this.previews[a.id]?.at ?? lastAt(a)));
	}
	get unread() {
		return [...this.chats, ...this.hostedChats].reduce((n, c) => n + (this.previews[c.id]?.unread ?? 0), 0);
	}

	// ---- 연락처 ----
	async loadContacts() {
		const o = this.prefs.owner;
		if (!o) return void (this.contacts = []);
		const key = ownerKey(o);
		this.contactsFor = key;
		const list = await call(commands.listPhoneContacts(o.kind, o.id), { ...src, silent: true }).catch(() => []);
		if (this.contactsFor === key) this.contacts = list;
	}
	hasContact(w: Who) {
		return this.contacts.some((c) => c.contactKind === w.kind && c.contactId === w.id);
	}
	async addContact(w: Who) {
		const o = this.prefs.owner;
		if (!o) return;
		const c = await call(commands.addPhoneContact(o.kind, o.id, w.kind, w.id), src);
		if (!this.hasContact(w)) this.contacts = [...this.contacts, c];
	}
	async removeContact(w: Who) {
		const o = this.prefs.owner;
		if (!o) return;
		await call(commands.removePhoneContact(o.kind, o.id, w.kind, w.id), src);
		this.contacts = this.contacts.filter((c) => !(c.contactKind === w.kind && c.contactId === w.id));
	}
	/** 호감도 0~100 (5-A-4) */
	/** 캐릭터의 수다스러움 (ADR-038 ③, 0~100) */
	async talkativeness(characterId: string) {
		return call(commands.getCharacterTalkativeness(characterId), { ...src, silent: true }).catch(() => 50);
	}
	async setTalkativeness(characterId: string, value: number) {
		await call(commands.setCharacterTalkativeness(characterId, Math.max(0, Math.min(100, Math.round(value)))), src);
	}
	/** 이 연락처가 먼저 말을 걸 수 있는가 (5-A-8, 기본 꺼짐) */
	async setProactive(w: Who, on: boolean) {
		const o = this.prefs.owner;
		if (!o) return;
		await call(commands.setPhoneContactProactive(o.kind, o.id, w.kind, w.id, on), src);
		const c = this.contacts.find((x) => x.contactKind === w.kind && x.contactId === w.id);
		if (c) c.proactive = on;
	}

	async setStatus(w: Who, status: string) {
		const o = this.prefs.owner;
		if (!o) return;
		await call(commands.setPhoneContactStatus(o.kind, o.id, w.kind, w.id, status), src);
		const c = this.contacts.find((x) => x.contactKind === w.kind && x.contactId === w.id);
		if (c) c.status = status.trim();
		const k = ownerKey(w);
		if (this.prefs.profiles[k]) {
			this.prefs.profiles[k] = { ...this.prefs.profiles[k], status: status.trim(), updatedAt: Date.now() };
			this.save();
		}
	}

	/** 캐릭터 개인 페이지(SNS 프로필) 조회 */
	getProfile(key: string): PhoneProfileData | null {
		return this.prefs.profiles[key] ?? null;
	}
	/** 캐릭터 개인 페이지(SNS 프로필) 저장 */
	saveProfile(key: string, data: PhoneProfileData) {
		this.prefs.profiles = { ...this.prefs.profiles, [key]: { ...data, updatedAt: Date.now() } };
		this.save();
	}

	// ---- 대화 ----
	/** 연락처에서 대화방 열기: 없으면 만들고, 연락처에도 넣음 */
	async open(w: Who): Promise<Conversation | null> {
		const o = this.prefs.owner;
		if (!o) return null;
		if (!this.hasContact(w)) await this.addContact(w);
		if (o.kind === "persona") {
			if (w.kind !== "character") return null;
			return library.phoneConversation(o.id, w.id);
		}
		// 캐릭터 폰: 대화는 주인 캐릭터에 붙고, 상대는 meta에 적음
		const found = library.conversations.find((c) => {
			const m = phoneMeta(c);
			return c.mode === "phone" && m?.owner.kind === "character" && m.owner.id === o.id && m.contact.kind === w.kind && m.contact.id === w.id;
		});
		if (found) return found;
		const conv = await call(
			commands.createConversation({
				title: lookup(w)?.name ?? get(_)("phoneStore.defaultChatTitle"),
				characterId: o.id,
				personaId: library.personas[0]?.id ?? "default",
				worldInfoIds: [],
				mode: "phone",
				meta: { phone: { owner: { kind: o.kind, id: o.id }, contact: { kind: w.kind, id: w.id } } },
			}),
			src,
		);
		library.conversations = [conv, ...library.conversations];
		return conv;
	}

	async loadPreviews(only?: Conversation[]) {
		const chats = only ?? [...this.chats, ...this.hostedChats];
		await Promise.all(
			chats.map(async (c) => {
				const msgs = await call(commands.getMessages(c.id, 30, null), { ...src, silent: true }).catch(() => [] as Message[]);
				// 느린 대화 하나가 남아 있어도 먼저 끝난 방의 미리보기와 목록은 바로 갱신한다.
				this.setPreview(c.id, msgs);
			}),
		);
	}
	previewText(convId: string) {
		if (incoming.ringing?.conversationId === convId || incoming.accepted?.conversationId === convId) return get(_)("phoneCall.incoming");
		return this.previews[convId]?.text;
	}
	setPreview(convId: string, all: Message[]) {
		// 늦게 오는 답·읽씹은 보일 때까지 목록에도 없다 (5-A-5)
		const now = Date.now();
		const msgs = all.filter((m) => !isHiddenReply(m, now));
		const last = msgs.at(-1);
		if (!last) {
			delete this.previews[convId];
			return;
		}
		const read = this.prefs.lastRead[convId] ?? 0;
		const call = callMeta(last);
		const timing = call?.voiceCallId ? (library.conversation(convId)?.meta as { phoneCalls?: Record<string, CallTimes> } | null)?.phoneCalls?.[call.voiceCallId] : undefined;
		const lastLine = call ? undefined : bubbles(last.content).at(-1);
		this.previews[convId] = {
			text: call ? get(_)(call.callInvite && !timing ? "phoneCall.missed" : "phoneCall.ended") : lastLine ? (lastLine.kind === "image" ? get(_)("phoneStore.photoPreview") : lastLine.kind === "transfer" ? get(_)("phoneUi.transferPreview") : lastLine.kind === "sticker" ? get(_)("phoneUi.stickerPreview") : lastLine.kind === "invite" ? get(_)("phoneUi.invitedLine", { values: { name: lastLine.text } }) : lastLine.text) : "",
			at: timing?.endedAt ?? arrivedAt(last),
			role: last.role,
			unread: msgs.filter((m) => m.role === "assistant" && !callMeta(m) && arrivedAt(m) > read).reduce((n, m) => n + Math.max(1, bubbles(m.content).length), 0),
		};
	}
	markRead(convId: string) {
		this.prefs.lastRead[convId] = Date.now();
		this.save();
		const p = this.previews[convId];
		if (p) p.unread = 0;
	}
}

export const phone = new PhoneState();
