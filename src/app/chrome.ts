import { layout } from "./layout.svelte";
import { nav } from "./nav.svelte";

/**
 * 앱 타이틀바를 숨기는지. 게임 플레이 화면은 집중 모드(사이드바 숨김)일 때만(M50-4, 모바일은 늘),
 * 모바일 폰 화면은 몰입을 위해. 오른쪽 패널은 타이틀바가 없을 때만 자체 탭 줄을 그린다 (M96-6)
 */
export function titlebarHidden(): boolean {
	return (nav.current.page === "game" && !!nav.current.sessionId && (layout.mobile || !layout.sidebar)) || (layout.mobile && nav.current.page === "phone");
}
