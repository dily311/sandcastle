// 몰래 보내기 단축키 (5-L-3, ADR-039 추가): 응답 없이 지금 입력을 저장. 폰 대화방·일반 대화 입력칸이 자기를 등록하고,
// 단축키(동작 "chat.silentSend")는 마지막으로 등록(또는 초점)된 입력칸을 부른다.
type Handler = () => void;

class SilentSend {
	private stack = $state<Handler[]>([]);

	/** 입력칸이 보이는 동안 등록 (초점을 받으면 다시 불러 맨 위로). 돌려준 함수로 뺀다 */
	register(fn: Handler): () => void {
		this.stack = [...this.stack.filter((f) => f !== fn), fn];
		return () => (this.stack = this.stack.filter((f) => f !== fn));
	}
	get available() {
		return this.stack.length > 0;
	}
	run() {
		this.stack.at(-1)?.();
	}
}

export const silentSend = new SilentSend();
