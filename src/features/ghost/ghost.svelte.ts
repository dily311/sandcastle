// 대필 (5-D, ADR-018): 입력칸에 채우는 AI 초안의 화면 상태. 대화마다 따로 (대화를 바꿔도 다른 대화의 입력을 건드리지 않게)
import { Channel } from "@tauri-apps/api/core";
import type { StreamPayload } from "$ipc/bindings";
import { call, commands } from "$shared/ipc/client";

const src = { source: "ghost" };

/** 대화별 대필 상태 머신 (없는 키 = idle) */
export type GhostConvState =
	| { phase: "streaming"; before: string }
	| { phase: "ready"; before: string; result: string };

class GhostStore {
	private states = $state<Record<string, GhostConvState>>({});

	isRunning(convId: string) {
		return this.states[convId]?.phase === "streaming";
	}

	/** 초안(없을 수 있음)으로 AI에게 요청. 쓰는 대로 입력칸에 채우고, 실패하면 원래 입력으로 되돌린다. 마지막 글을 돌려준다(실패·멈춤은 null) */
	async run(convId: string, brief: string | null, getDraft: () => string, setDraft: (v: string) => void): Promise<string | null> {
		if (this.states[convId]?.phase === "streaming") return null;
		const before = getDraft();
		this.states[convId] = { phase: "streaming", before };
		let acc = "";
		const ch = new Channel<StreamPayload>();
		ch.onmessage = (p) => {
			acc += p.chunk;
			setDraft(acc);
		};
		try {
			const text = await call(commands.ghostwrite(convId, brief, ch), src);
			setDraft(text);
			this.states[convId] = { phase: "ready", before, result: text };
			return text;
		} catch {
			// 실패(토스트는 call이 띄움)·멈춤: 받은 글이 있으면 두고, 없으면 원래 입력으로
			if (acc.trim()) {
				this.states[convId] = { phase: "ready", before, result: acc };
			} else {
				setDraft(before);
				delete this.states[convId];
			}
			return null;
		}
	}

	cancel(convId: string) {
		void call(commands.ghostwriteCancel(convId), { ...src, silent: true }).catch(() => {});
	}

	/** 원래 입력으로 */
	undo(convId: string, setDraft: (v: string) => void) {
		const s = this.states[convId];
		setDraft(s ? s.before : "");
		delete this.states[convId];
	}

	canUndo(convId: string, draft: string) {
		const s = this.states[convId];
		return s?.phase === "ready" && draft === s.result;
	}

	/** 보낼 때: 대필을 거친 글이었나 (한 번 읽으면 지움) */
	takeUsed(convId: string) {
		const u = this.states[convId]?.phase === "ready";
		delete this.states[convId];
		return u;
	}

	/** 입력을 비웠으면 대필 표시를 거둔다 */
	cleared(convId: string) {
		if (this.states[convId]?.phase === "ready") delete this.states[convId];
	}
}

export const ghost = new GhostStore();
