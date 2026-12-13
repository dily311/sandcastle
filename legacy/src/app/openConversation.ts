// 대화 하나를 그 대화가 사는 화면에서 연다 (M73): 일반 대화방 → 캐릭터 화면, 전역 폰 대화 → 폰 메시지,
// 대화방 폰 대화 → 그 대화방으로 가서 오른쪽 패널의 폰 탭에서 그 폰 대화를 연다
import { nav } from "$app/nav.svelte";
import { panel } from "$app/panel.svelte";
import { library, type Conversation } from "$features/character/library.svelte";
import { chatPhone } from "$features/phone/chatPhone.svelte";

export function openConversation(conv: Conversation) {
	if (conv.mode !== "phone") {
		void nav.go({ page: "character", charId: conv.characterId ?? undefined, convId: conv.id });
		return;
	}
	const host = conv.hostConversationId ? library.conversation(conv.hostConversationId) : undefined;
	if (!host) {
		void nav.go({ page: "phone", app: "messages", convId: conv.id });
		return;
	}
	chatPhone.openRequest = { hostId: host.id, roomId: conv.id };
	void nav.go({ page: "character", charId: host.characterId ?? undefined, convId: host.id });
	panel.show("phone");
}
