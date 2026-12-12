import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { operation } from "$app/operation";
import { openConversation } from "$app/openConversation";
import { panel } from "$app/panel.svelte";
import type { Conversation } from "$features/character/library.svelte";
import { call, commands } from "$shared/ipc/client";
import { promptText } from "$shared/stores/confirm.svelte";
import { toasts } from "$shared/stores/toast.svelte";

export function returnToChat(host: Conversation) {
	panel.closeSheet();
	openConversation(host);
}

export async function changeScene(from: Conversation, to: Conversation): Promise<boolean> {
	const meet = from.mode === "phone";
	const tr = get(_);
	const summary = await promptText({
		title: tr(meet ? "sceneSwitch.meet" : "sceneSwitch.text"),
		message: tr("sceneSwitch.optional"),
		input: { value: "", allowEmpty: true, placeholder: tr(meet ? "sceneSwitch.meetHint" : "sceneSwitch.textHint") },
		confirmLabel: tr("sceneSwitch.confirm"),
	});
	if (summary === null) return false;
	const line = summary.trim();
	await operation(["transition", from.id, to.id, line], key =>
		call(commands.timelineTransition(from.id, to.id, line, key), { source: "phone" }));
	if (meet) returnToChat(to);
	else openConversation(to);
	toasts.success(tr(meet ? "sceneSwitch.met" : "sceneSwitch.texting"));
	return true;
}
