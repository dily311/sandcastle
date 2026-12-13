// 다른 창에서 받는 중인 대화 (5-I-3, ADR-037): 같은 대화를 여러 창에 띄웠을 때, 받는 글은 보낸 창에만 흐르므로
// 나머지 창은 작업 이벤트(`task-event`)로 "입력 중…"만 보여 준다. 메신저·대화방 창에서만 듣는다.
import { onEvent } from "$shared/ipc/events";

export type TaskEv = { type: string; data?: { taskId?: string; taskType?: string; ownerRef?: string | null } };
const END = new Set(["completed", "failed", "cancelled", "interrupted"]);

/** 작업 id → 대화 id. 채팅 생성 작업이 대기에 들어오면 넣고, 끝나면 뺀다 (순수) */
export function reduceTyping(state: Record<string, string>, e: TaskEv): Record<string, string> {
	const id = e.data?.taskId;
	if (!id) return state;
	if (e.type === "queued" && e.data?.taskType === "chat_stream" && e.data.ownerRef) return { ...state, [id]: e.data.ownerRef };
	if (END.has(e.type) && id in state) {
		const next = { ...state };
		delete next[id];
		return next;
	}
	return state;
}

class RemoteTyping {
	tasks = $state<Record<string, string>>({});
	private listening = false;

	listen() {
		if (this.listening) return;
		this.listening = true;
		void onEvent<TaskEv>("task-event", (e) => (this.tasks = reduceTyping(this.tasks, e)));
	}
	/** 이 대화에 응답을 만드는 작업이 있는가 */
	busy(convId: string) {
		return Object.values(this.tasks).includes(convId);
	}
}

export const remoteTyping = new RemoteTyping();
