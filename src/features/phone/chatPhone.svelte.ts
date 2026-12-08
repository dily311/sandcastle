// 대화방 폰: 대화방(host) 하나에 딸린 폰. 주인은 그 대화방의 페르소나, 연락처는
// 대화방 캐릭터 + 따로 넣은 캐릭터 + 커스텀 연락처(로어북 항목에서 복사한 것 포함).
// 대화는 host_conversation_id로 대화방에 묶여 같이 지워지고 같이 분기된다
import type { AvatarFit, ChatPhoneContact, PhoneCustomContact_Serialize as PhoneCustomContact, PhoneCustomContactInput_Deserialize as PhoneCustomContactInput, WorldInfoEntry } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";
import { library, type Conversation } from "$features/character/library.svelte";
import { CAST_CATEGORY } from "$features/lorebook/lorebook.svelte";
import { lookup, phoneMeta } from "./phone.svelte";

export type { PhoneCustomContact, PhoneCustomContactInput };
const src = { source: "phone" };

/** 폰 화면에 보일 사람 하나 (페르소나·캐릭터·커스텀 연락처) */
export interface Look {
	kind: "persona" | "character" | "custom";
	id: string;
	name: string;
	avatar: string | null;
	avatarFit: AvatarFit | null;
	color: string | null;
	description: string;
}

export const customLook = (c: PhoneCustomContact): Look => ({
	kind: "custom",
	id: c.id,
	name: c.name,
	avatar: c.avatar,
	avatarFit: (c.avatarFit as AvatarFit | null) ?? null,
	color: c.color,
	description: c.description,
});

/** 로어북 항목 → 연락처 이름 (다인봇 대사 이름 → 제목 → 첫 키워드) */
export const entryName = (e: Pick<WorldInfoEntry, "castName" | "comment" | "keys">) => e.castName.trim() || e.comment.trim() || e.keys[0]?.trim() || "";

/** 로어북 항목 중 등장인물로 보이는 것: 다인봇 대사 이름이 있거나 캐릭터 분류 */
export const isPersonEntry = (e: WorldInfoEntry) => !!e.castName.trim() || e.category.trim() === CAST_CATEGORY;

class ChatPhoneState {
	/** 지금 보고 있는 대화방 */
	host = $state<string | null>(null);
	characters = $state<ChatPhoneContact[]>([]);
	custom = $state<PhoneCustomContact[]>([]);
	loading = $state(false);
	/** 커스텀 연락처 id → 연락처 (다른 대화방 폰 창에서도 이름·그림을 찾도록 모아 둠) */
	known = $state<Record<string, PhoneCustomContact>>({});

	async load(hostId: string) {
		this.host = hostId;
		this.loading = true;
		try {
			const [chars, custom] = await Promise.all([
				call(commands.listChatPhoneContacts(hostId), {
					...src,
					silent: true,
				}).catch(() => [] as ChatPhoneContact[]),
				call(commands.listPhoneCustomContacts(hostId, null, null), {
					...src,
					silent: true,
				}).catch(() => [] as PhoneCustomContact[]),
			]);
			if (this.host !== hostId) return;
			this.characters = chars;
			this.custom = custom;
			for (const c of custom) this.known[c.id] = c;
		} finally {
			if (this.host === hostId) this.loading = false;
		}
	}

	/** 대화방 폰의 대화들 (최근 순) */
	chats(hostId: string): Conversation[] {
		return library.conversations.filter((c) => c.mode === "phone" && c.hostConversationId === hostId);
	}

	async addCharacter(hostId: string, characterId: string) {
		const c = await call(commands.addChatPhoneContact(hostId, characterId), src);
		if (this.host === hostId && !this.characters.some((x) => x.characterId === characterId)) this.characters = [...this.characters, c];
	}
	async removeCharacter(hostId: string, characterId: string) {
		await call(commands.removeChatPhoneContact(hostId, characterId), src);
		if (this.host === hostId) this.characters = this.characters.filter((x) => x.characterId !== characterId);
	}

	async saveCustom(input: PhoneCustomContactInput) {
		const c = await call(commands.upsertPhoneCustomContact(input), src);
		this.known[c.id] = c;
		if (this.host && c.hostConversationId === this.host) {
			const i = this.custom.findIndex((x) => x.id === c.id);
			this.custom = i < 0 ? [...this.custom, c] : this.custom.map((x) => (x.id === c.id ? c : x));
		}
		return c;
	}
	/** 지우면 그 연락처와의 폰 대화도 같이 지워진다 (백엔드) */
	async removeCustom(id: string) {
		await call(commands.deletePhoneCustomContact(id), src);
		this.custom = this.custom.filter((x) => x.id !== id);
		delete this.known[id];
		library.conversations = library.conversations.filter((c) => {
			const m = phoneMeta(c);
			return !(m?.contact.kind === ("custom" as string) && m.contact.id === id);
		});
	}

	/** 로어북 항목 → 커스텀 연락처로 복사 (복사본이라 로어북을 고쳐도 연락처는 그대로) */
	async importEntry(hostId: string, personaId: string, e: WorldInfoEntry) {
		return this.saveCustom({
			hostConversationId: hostId,
			ownerKind: "persona",
			ownerId: personaId,
			name: entryName(e),
			description: e.content,
		});
	}

	/** 연락처와의 대화방 열기 (없으면 만듦) */
	async open(hostId: string, kind: "character" | "custom", id: string): Promise<Conversation> {
		const conv = await call(commands.openChatPhoneConversation(hostId, kind, id), src);
		if (!library.conversation(conv.id)) library.conversations = [conv, ...library.conversations];
		return library.conversation(conv.id) ?? conv;
	}

	/** 커스텀 연락처를 모르면 불러 둠 (대화방 폰 창이 따로 열렸을 때) */
	async ensureCustom(id: string) {
		if (this.known[id]) return;
		const c = await call(commands.getPhoneCustomContact(id), {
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

/** 대화방 폰의 상대: 커스텀 연락처면 그 연락처, 아니면 캐릭터 */
export function hostedContact(conv: Conversation): Look | undefined {
	const m = (conv.meta as { phone?: { contact?: { kind?: string; id?: string } } } | null)?.phone?.contact;
	if (m?.kind === "custom" && m.id) {
		const c = chatPhone.known[m.id];
		if (!c) void chatPhone.ensureCustom(m.id);
		return c ? customLook(c) : undefined;
	}
	const ch = lookup(conv.characterId ? { kind: "character", id: conv.characterId } : null);
	return ch ? { ...ch, kind: "character" } : undefined;
}

/** SNS 게시물·댓글을 쓴 사람의 표시 정보: 캐릭터·페르소나, 또는 대화방 폰의 커스텀 연락처 */
export function authorLook(kind: string, id: string | null | undefined): Look | undefined {
	if (!id) return undefined;
	if (kind === "custom") {
		const c = chatPhone.known[id];
		if (!c) void chatPhone.ensureCustom(id);
		return c ? customLook(c) : undefined;
	}
	if (kind !== "character" && kind !== "persona") return undefined;
	const w = lookup({ kind, id });
	return w ? { ...w, kind } : undefined;
}
