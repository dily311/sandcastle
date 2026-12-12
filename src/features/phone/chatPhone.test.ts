import { expect, it, vi } from "vitest";
import type { Conversation } from "$features/character/library.svelte";

const rooms: Conversation[] = [];
vi.mock("$features/character/library.svelte", () => ({
	library: {
		get conversations() {
			return rooms;
		},
		conversation: (id: string) => rooms.find((c) => c.id === id),
		convPersonaId: (c: Conversation) => c.personaId || "default",
	},
}));
const { chatPhone } = await import("./chatPhone.svelte");

const room = (id: string, personaId: string) => ({ id, mode: "phone", hostConversationId: "host", characterId: "sera", personaId, meta: null }) as unknown as Conversation;

it("대화방 폰은 그 대화방의 지금 페르소나 방을 먼저, 없으면 페르소나를 저장하지 않은 예전 방을 쓴다", () => {
	rooms.splice(0, rooms.length, { id: "host", mode: "chat", personaId: "min" } as Conversation, room("old", ""), room("jun", "jun"));
	expect(chatPhone.chatWith("host", "character", "sera")?.id).toBe("old");
	rooms.push(room("min", "min"));
	expect(chatPhone.chatWith("host", "character", "sera")?.id).toBe("min");
});
