// 대화방 폰: 대화방(host) 하나에 딸린 폰. 주인은 그 대화방의 페르소나, 연락처는
// 대화방 캐릭터 + 따로 넣은 캐릭터 + 출연진(M46: 캐릭터 출연진 중 이 대화방에서 끈 것 빼고 + 대화방 출연진).
// 출연진은 "출연진" 탭에서 고친다. 대화는 host_conversation_id로 대화방에 묶여 같이 지워지고 같이 분기된다
import { castFit } from "$features/cast/cast.svelte";
import type { AvatarFit, CastMember_Serialize as CastMember, ChatPhoneContact } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { confirmAction } from "$shared/stores/confirm.svelte";
import { library, type Conversation } from "$features/character/library.svelte";
import { isMultiBotChar, lookup, phone } from "./phone.svelte";

export type { CastMember };
const src = { source: "phone" };

/** 폰 화면에 보일 사람 하나 (페르소나·캐릭터·출연진), 또는 단체 채팅방(M68) 하나 */
export interface Look {
	kind: "persona" | "character" | "cast" | "group";
	id: string;
	name: string;
	avatar: string | null;
	avatarFit: AvatarFit | null;
	color: string | null;
	description: string;
}

export const castLook = (c: CastMember): Look => ({
	kind: "cast",
	id: c.id,
	name: c.name,
	avatar: c.avatar,
	avatarFit: castFit(c.avatarFit),
	color: c.color,
	description: c.description,
});

class ChatPhoneState {
	/** 지금 보고 있는 대화방 */
	host = $state<string | null>(null);
	characters = $state<ChatPhoneContact[]>([]);
	cast = $state<CastMember[]>([]);
	loading = $state(false);
	/** 출연진 id → 출연진 (다른 대화방 폰 창·SNS에서도 이름·그림을 찾도록 모아 둠) */
	known = $state<Record<string, CastMember>>({});
	/** 대화방마다 패널 폰에서 마지막으로 연 화면·폰 대화 (대화를 바꿨다 돌아오면 그대로, 앱을 끄면 처음부터) */
	readonly views = new Map<string, { screen: string; roomId: string | null }>();
	/** 다른 화면(전역 폰의 대화방 링크)이 "이 대화방 패널 폰에서 이 폰 대화를 열어 줘" */
	openRequest = $state<{ hostId: string; roomId: string } | null>(null);
	/** 폰에서 "만나서 이어가기"를 확정함: 그 대화방 화면이 열리면 한 번 응답을 만든다 (M127) */
	meetRequest = $state<{ hostId: string; phoneId: string } | null>(null);

	async load(hostId: string) {
		this.host = hostId;
		this.loading = true;
		try {
			const [chars, cast] = await Promise.all([
				call(commands.listChatPhoneContacts(hostId), {
					...src,
					silent: true,
				}).catch(() => [] as ChatPhoneContact[]),
				call(commands.listRoomPhoneCast(hostId), {
					...src,
					silent: true,
				}).catch(() => [] as CastMember[]),
			]);
			if (this.host !== hostId) return;
			this.characters = chars;
			this.cast = cast;
			for (const c of cast) this.known[c.id] = c;
		} finally {
			if (this.host === hostId) this.loading = false;
		}
	}

	/** 대화방 폰의 대화들 (최근 순) */
	chats(hostId: string): Conversation[] {
		return library.conversations.filter((c) => c.mode === "phone" && c.hostConversationId === hostId);
	}

	/** 대화방 폰에서 이 상대(캐릭터 또는 출연진)와의 폰 대화: 그 대화방의 지금 페르소나 방, 없으면 페르소나를 저장하지 않은 예전 방 */
	chatWith(hostId: string, kind: "character" | "cast", id: string): Conversation | undefined {
		const host = library.conversation(hostId);
		const persona = host ? library.convPersonaId(host) : null;
		const rooms = this.chats(hostId).filter((c) => {
			const contact = (c.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			const same = kind === "cast" ? contact?.kind === "cast" && contact.id === id : c.characterId === id && !contact?.kind;
			return same && (!c.personaId || c.personaId === persona);
		});
		return rooms.find((c) => !!c.personaId) ?? rooms[0];
	}
	/** 선톡 스위치 (M52-1): 그 폰 대화의 meta.phone.proactive */
	proactive(hostId: string, kind: "character" | "cast", id: string): boolean {
		const c = this.chatWith(hostId, kind, id);
		return !!(c?.meta as { phone?: { proactive?: boolean } } | null)?.phone?.proactive;
	}
	/** 켜면 폰 대화가 없을 때 만든다(선톡은 그 대화로 옴). 끄면 미리 쓴 선톡도 지운다 */
	async setProactive(hostId: string, kind: "character" | "cast", id: string, on: boolean) {
		const c = await call(commands.setChatPhoneProactive(hostId, kind, id, on), src);
		if (c) await library.refresh(c.id);
	}

	async addCharacter(hostId: string, characterId: string) {
		const c = await call(commands.addChatPhoneContact(hostId, characterId), src);
		if (this.host === hostId && !this.characters.some((x) => x.characterId === characterId)) this.characters = [...this.characters, c];
	}
	async removeCharacter(hostId: string, characterId: string) {
		await call(commands.removeChatPhoneContact(hostId, characterId), src);
		if (this.host === hostId) this.characters = this.characters.filter((x) => x.characterId !== characterId);
	}

	/** 출연진을 지운 뒤: 백엔드가 그 사람과의 폰 대화도 지웠으므로 목록에서 뺀다 */
	forgetCast(id: string) {
		this.cast = this.cast.filter((x) => x.id !== id);
		delete this.known[id];
		library.conversations = library.conversations.filter((c) => {
			const m = (c.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return !(m?.kind === "cast" && m.id === id);
		});
	}

	/** 연락처와의 대화방 열기 (없으면 만듦) */
	async open(hostId: string, kind: "character" | "cast", id: string): Promise<Conversation> {
		const conv = await call(commands.openChatPhoneConversation(hostId, kind, id), src);
		if (!library.conversation(conv.id)) library.conversations = [conv, ...library.conversations];
		return library.conversation(conv.id) ?? conv;
	}

	/** 출연진을 모르면 불러 둠 (대화방 폰 창이 따로 열렸을 때) */
	async ensureCast(id: string) {
		if (this.known[id]) return;
		const c = await call(commands.getCastMember(id), {
			...src,
			silent: true,
		}).catch(() => null);
		if (c) this.known[id] = c;
	}
}

export const chatPhone = new ChatPhoneState();

/** 대화방 폰의 주인 (그 대화방의 페르소나) */
export function hostedOwner(conv: Conversation): Look | undefined {
	const p = lookup({ kind: "persona", id: library.convPersonaId(conv) });
	return p ? { ...p, kind: "persona" } : undefined;
}

/** 대화방 폰의 상대: 출연진이면 그 사람, 아니면 캐릭터 */
export function hostedContact(conv: Conversation): Look | undefined {
	const m = (conv.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
	if (m?.kind === "cast" && m.id) {
		const c = chatPhone.known[m.id];
		if (!c) void chatPhone.ensureCast(m.id);
		return c ? castLook(c) : undefined;
	}
	const ch = lookup(conv.characterId ? { kind: "character", id: conv.characterId } : null);
	return ch ? { ...ch, kind: "character" } : undefined;
}

/** SNS 게시물·댓글을 쓴 사람의 표시 정보: 캐릭터·페르소나, 또는 대화방 폰의 출연진 */
export function authorLook(kind: string, id: string | null | undefined): Look | undefined {
	if (!id) return undefined;
	if (kind === "cast") {
		const c = chatPhone.known[id];
		if (!c) void chatPhone.ensureCast(id);
		return c ? castLook(c) : undefined;
	}
	if (kind !== "character" && kind !== "persona") return undefined;
	const w = lookup({ kind, id });
	return w ? { ...w, kind } : undefined;
}

// ---- 단체 채팅방 (M68): 방을 만들고 친구(캐릭터·대화방 폰의 출연진)를 초대한다 ----

/** 단체 채팅방 멤버 (캐릭터 폰이면 페르소나도) */
export interface GroupMember {
	kind: "character" | "cast" | "persona";
	id: string;
}

/** 대화가 단체 채팅방이면 멤버, 아니면 null (meta.phone.contact.kind === "group") */
export function groupMembers(c: Conversation | null | undefined): GroupMember[] | null {
	const p = (c?.meta as { phone?: { contact?: { kind?: string }; group?: { members?: GroupMember[] } } } | null)?.phone;
	if (p?.contact?.kind !== "group") return null;
	return (p.group?.members ?? []).filter((m) => (m.kind === "character" || m.kind === "cast" || m.kind === "persona") && !!m.id);
}

/** 단체 채팅방에 나(폰 주인)도 있는가 (M69). 빼면 멤버끼리 대화하고 나는 지켜보기만 */
export function groupWithOwner(c: Conversation | null | undefined): boolean {
	return (c?.meta as { phone?: { group?: { withOwner?: boolean } } } | null)?.phone?.group?.withOwner !== false;
}

/** 멤버 한 사람의 표시 정보 (지워졌으면 undefined) */
export function memberLook(m: GroupMember): Look | undefined {
	if (m.kind === "cast") {
		const c = chatPhone.known[m.id];
		if (!c) void chatPhone.ensureCast(m.id);
		return c ? castLook(c) : undefined;
	}
	const w = lookup({ kind: m.kind, id: m.id });
	return w ? { ...w } : undefined;
}

/** 단체 채팅방의 표시 정보: 이름은 방 제목, 설명은 멤버 이름 */
export function groupLook(c: Conversation, members: GroupMember[]): Look {
	const names = members.map((m) => memberLook(m)?.name).filter(Boolean);
	return { kind: "group", id: c.id, name: c.title, avatar: null, avatarFit: null, color: null, description: names.join(", ") };
}

/** 폰 대화의 상대 표시: 단체 채팅방 → 대화방 폰 → 전역 폰 */
export function roomLook(c: Conversation): Look | undefined {
	const g = groupMembers(c);
	if (g) return groupLook(c, g);
	if (c.hostConversationId) return hostedContact(c);
	const w = lookup(phone.contactOf(c));
	return w ? { ...w } : undefined;
}

/** 채팅방에 부를 수 있는 사람: 전역 폰은 캐릭터(다인봇 제외, 캐릭터 폰이면 다른 캐릭터와 페르소나), 대화방 폰은 그 대화방의 캐릭터 연락처와 출연진 */
export async function groupCandidates(hostId: string | null): Promise<Look[]> {
	if (!hostId) {
		const o = phone.prefs.owner;
		const chars = library.characters.filter((c) => !(o?.kind === "character" && o.id === c.id) && !isMultiBotChar(c)).map((c) => lookup({ kind: "character", id: c.id }));
		const personas = o?.kind === "character" ? library.personas.map((p) => lookup({ kind: "persona", id: p.id })) : [];
		return [...chars, ...personas].filter((w) => !!w).map((w) => ({ ...w }));
	}
	const [chars, cast] = await Promise.all([
		call(commands.listChatPhoneContacts(hostId), { ...src, silent: true }).catch(() => [] as ChatPhoneContact[]),
		call(commands.listRoomPhoneCast(hostId), { ...src, silent: true }).catch(() => [] as CastMember[]),
	]);
	for (const c of cast) chatPhone.known[c.id] = c;
	const out: Look[] = [];
	const seen = new Set<string>();
	const add = (id: string) => {
		const w = lookup({ kind: "character", id });
		if (!w || seen.has(id)) return;
		seen.add(id);
		out.push({ ...w, kind: "character" });
	};
	const hostChar = library.conversation(hostId)?.characterId;
	if (hostChar && !cast.length && !isMultiBotChar(library.character(hostChar))) add(hostChar);
	for (const c of chars) add(c.characterId);
	for (const c of cast) out.push(castLook(c));
	return out;
}

/** 단체 채팅방 만들기. `hostId`가 있으면 그 대화방 폰(주인은 대화방의 페르소나), 없으면 전역 폰 주인 */
export async function createGroup(hostId: string | null, title: string, members: GroupMember[], withOwner = true): Promise<Conversation | null> {
	const o = hostId ? { kind: "persona", id: "" } : phone.prefs.owner;
	if (!o) return null;
	const conv = await call(commands.createPhoneGroup(o.kind, o.id, hostId, title, members, withOwner), src);
	library.put(conv);
	return conv;
}

/** 단체 채팅방 멤버 바꾸기 (초대·내보내기) */
export async function setGroupMembers(convId: string, members: GroupMember[], withOwner: boolean): Promise<Conversation> {
	const conv = await call(commands.setPhoneGroupMembers(convId, members, withOwner), src);
	library.put(conv);
	return conv;
}

/** 채팅방 나가기: 나(폰 주인)만 빠지고 남은 멤버끼리 대화한다 (지켜보기 방, M69). 둘 이상 남을 때만 */
export async function leaveRoom(c: Conversation): Promise<boolean> {
	const members = groupMembers(c);
	if (!members || members.length < 2) return false;
	const t = get(_);
	const ok = await confirmAction({ title: t("phoneUi.leaveRoomTitle"), message: t("phoneUi.leaveRoomBody"), confirmLabel: t("phoneUi.leaveRoomMenu") });
	if (!ok) return false;
	await setGroupMembers(c.id, members, false);
	return true;
}

/** 채팅방 지우기 (휴지통으로). 지웠으면 true */
export async function deleteRoom(c: Conversation): Promise<boolean> {
	const t = get(_);
	const ok = await confirmAction({ title: t("phoneUi.deleteRoomTitle", { values: { title: c.title } }), message: t("phoneUi.deleteRoomBody"), confirmLabel: t("common.delete"), danger: true });
	if (!ok) return false;
	await library.remove(c.id);
	return !library.conversation(c.id);
}
