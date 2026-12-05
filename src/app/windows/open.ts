// 폰·대화방 창 열기 (데스크톱). 창 제목은 지금 언어로 넘긴다
import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { call, commands } from "$shared/ipc/client";

export async function openPhoneWindow() {
	await call(commands.openPhoneWindow(get(_)("phoneUi.appPhone")), { source: "phone" });
}

export async function openChatWindow(conversationId: string, title: string) {
	await call(commands.openChatWindow(conversationId, title), { source: "phone" });
}
