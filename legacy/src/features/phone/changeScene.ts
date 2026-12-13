import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { openConversation } from "$app/openConversation";
import { panel } from "$app/panel.svelte";
import type { Conversation } from "$features/character/library.svelte";
import { confirmAction } from "$shared/stores/confirm.svelte";
import { chatPhone } from "./chatPhone.svelte";

export function returnToChat(host: Conversation) {
	panel.closeSheet();
	openConversation(host);
}

/** 폰 → 일반 대화: 확인한 뒤 대화방을 열고, 그 화면이 전환 기록과 첫 장면 응답을 한 번에 요청한다 (M127).
 * 일반 대화 → 폰: 문자는 이야기 속에서 실제로 보낸 것만 폰에 들어가므로 여기서는 폰을 열기만 한다 */
export async function changeScene(from: Conversation, to: Conversation): Promise<boolean> {
	if (from.mode !== "phone") {
		openConversation(to);
		return true;
	}
	const tr = get(_);
	const ok = await confirmAction({
		title: tr("sceneSwitch.menu"),
		message: tr("sceneSwitch.meetConfirm"),
		confirmLabel: tr("sceneSwitch.confirm"),
	});
	if (!ok) return false;
	chatPhone.meetRequest = { hostId: to.id, phoneId: from.id };
	returnToChat(to);
	return true;
}
