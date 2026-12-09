// 이 대화에서 도는 작업 (요약·기억 만들기)을 화면이 다시 열려도 알 수 있게: 실행 중인 작업 목록과 task-event로 판단한다.
// 패널 탭을 바꿔 카드가 사라졌다 다시 생겨도, 자동 실행이어도 "진행 중"이 보이고 끝나면 ondone을 부른다.
import { call, commands } from "$shared/ipc/client";
import { onEvent } from "$shared/ipc/events";

type TaskEv = { type: string; data?: { taskId?: string; ownerRef?: string | null } };

const ENDED = new Set(["completed", "failed", "cancelled"]);

export class RunningTask {
	running = $state(false);
	private ids = new Set<string>();
	private off: (() => void) | undefined;
	private closed = false;

	/** `feature`: 작업 기능 이름 (백엔드 FEATURE), `owner`: 대화 id */
	constructor(
		private feature: string,
		private owner: () => string,
		private ondone?: () => void,
	) {
		void onEvent<TaskEv>("task-event", (e) => {
			if (e.type === "queued" && e.data?.ownerRef === this.owner()) void this.check();
			else if (ENDED.has(e.type) && e.data?.taskId && this.ids.has(e.data.taskId)) void this.check();
		}).then((u) => (this.closed ? u() : (this.off = u)));
		void this.check();
	}

	/** 지금 도는 작업을 다시 확인한다 (대화가 바뀌면 부른다) */
	async check() {
		const owner = this.owner();
		const tasks = await call(commands.listActiveTasks(), { source: "task", silent: true }).catch(() => null);
		if (!tasks || owner !== this.owner()) return;
		const mine = tasks.filter((t) => t.feature === this.feature && t.ownerRef === owner);
		const was = this.running;
		this.ids = new Set(mine.map((t) => t.id));
		this.running = mine.length > 0;
		if (was && !this.running) this.ondone?.();
	}

	close() {
		this.closed = true;
		this.off?.();
	}
}
