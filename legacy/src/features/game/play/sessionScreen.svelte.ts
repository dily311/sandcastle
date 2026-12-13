// 플레이(세션)별로 고른 화면 (4-B-3). 세션 옵션(`game_session_options.screen`)에 저장된 값을 읽고 쓴다.
// 화면만 바뀌고 게임 데이터·진행 상태는 그대로다. null = 템플릿의 기본 화면.
import { call, commands } from "$shared/ipc/client";

const src = { source: "game" };

class SessionScreen {
	/** 값을 읽어 둔 세션 */
	sessionId = $state<string | null>(null);
	chosen = $state<string | null>(null);
	#seq = 0;

	async load(sessionId: string) {
		if (this.sessionId === sessionId) return;
		const seq = ++this.#seq;
		this.sessionId = null;
		const options = await call(commands.getGameSessionOptions(sessionId), { ...src, silent: true }).catch(() => null);
		if (seq !== this.#seq) return; // 그 사이 다른 세션을 열었음
		this.chosen = options?.screen ?? null;
		this.sessionId = sessionId;
	}

	async set(sessionId: string, screen: string | null) {
		await call(commands.setGameSessionScreen(sessionId, screen), src);
		if (this.sessionId === sessionId) this.chosen = screen;
	}
}

export const sessionScreen = new SessionScreen();
