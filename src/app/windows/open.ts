// 메신저·대화방 창 열기 (5-I, ADR-037, 데스크톱). 창 제목은 지금 언어로 넘긴다
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { call, commands } from "$shared/ipc/client";

export async function openMessengerWindow() {
	await call(commands.openMessengerWindow(get(_)("phoneUi.appMessages")), { source: "phone" });
}

export async function openChatWindow(conversationId: string, title: string) {
	await call(commands.openChatWindow(conversationId, title), { source: "phone" });
}
