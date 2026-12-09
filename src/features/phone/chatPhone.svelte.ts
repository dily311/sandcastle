// 대화방 폰: 대화방(host) 하나에 딸린 폰. 주인은 그 대화방의 페르소나, 연락처는
// 대화방 캐릭터 + 따로 넣은 캐릭터 + 출연진(M46: 캐릭터 출연진 중 이 대화방에서 끈 것 빼고 + 대화방 출연진).
// 출연진은 "출연진" 탭에서 고친다. 대화는 host_conversation_id로 대화방에 묶여 같이 지워지고 같이 분기된다
import { castFit } from "$features/cast/cast.svelte";
import type { AvatarFit, CastMember_Serialize as CastMember, ChatPhoneContact } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { library, type Conversation } from "$features/character/library.svelte";
import { lookup } from "./phone.svelte";

export type { CastMember };
const src = { source: "phone" };

/** 폰 화면에 보일 사람 하나 (페르소나·캐릭터·출연진) */
export interface Look {
	kind: "persona" | "character" | "cast";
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

	/** 대화방 폰에서 이 상대(캐릭터 또는 출연진)와의 폰 대화 */
	chatWith(hostId: string, kind: "character" | "cast", id: string): Conversation | undefined {
		return this.chats(hostId).find((c) => {
			const contact = (c.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
			return kind === "cast" ? contact?.kind === "cast" && contact.id === id : c.characterId === id && contact?.kind !== "cast";
		});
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
