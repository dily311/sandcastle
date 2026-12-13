// 알림을 누르면 그 대화방·폰 대화·게임으로 간다 (M73).
// - Windows: 토스트를 누르면 백엔드가 창을 앞으로 가져오고 `notify:open`을 보낸다
// - Android: 알림을 누르면 MainActivity가 갈 곳을 들고 있다가(SandcastleNotify.take) `sc-notify-open`으로 알린다. 앱이 꺼져 있었으면 시작할 때 꺼냄
import type { NotifyOpen } from "$ipc/bindings";
import { onEvent } from "$shared/ipc/events";
import { nav } from "$app/nav.svelte";
import { library } from "$features/character/library.svelte";
import { openConversation } from "./openConversation";

declare global {
	interface Window {
		SandcastleNotify?: { take(): string | null };
	}
}

let started = false;

async function open(target: NotifyOpen | null | undefined) {
	if (!target) return;
	if (target.game) {
		await nav.go({ page: "game" });
		return;
	}
	if (!target.convId) return;
	if (!library.loaded) await library.load();
	const conv = library.conversation(target.convId);
	if (conv) openConversation(conv);
}

function takeAndroid() {
	const raw = window.SandcastleNotify?.take();
	if (!raw) return;
	try {
		void open(JSON.parse(raw) as NotifyOpen);
	} catch {
		/* 잘못된 값은 무시 */
	}
}

export function watchNotifyOpen() {
	if (started) return;
	started = true;
	void onEvent<NotifyOpen>("notify:open", (p) => void open(p));
	if (window.SandcastleNotify) {
		window.addEventListener("sc-notify-open", takeAndroid);
		takeAndroid();
	}
}
