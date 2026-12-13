// 손가락으로 쓸기 판별 (5-C-4-1). 화면 가장자리에서 안쪽으로 쓸면 서랍/오른쪽 패널, 메시지 위를 옆으로 쓸면 다른 응답.
// 세로 스크롤과 헷갈리지 않게 옆으로 충분히(가로 60px) 그리고 세로로는 조금만(40px) 움직였을 때만 쓸기로 본다.

export const SWIPE_MIN_X = 60;
export const SWIPE_MAX_Y = 40;
/** 가장자리로 보는 폭 */
export const EDGE = 24;

export type Swipe = "left" | "right" | null;

/** 시작점에서 지금 점까지가 옆으로 쓸기인가 */
export function swipeOf(from: { x: number; y: number }, to: { x: number; y: number }): Swipe {
	const dx = to.x - from.x;
	const dy = Math.abs(to.y - from.y);
	if (dy > SWIPE_MAX_Y || Math.abs(dx) < SWIPE_MIN_X) return null;
	return dx > 0 ? "right" : "left";
}

/** 가장자리에서 시작했나: 왼쪽(서랍) / 오른쪽(오른쪽 패널) */
export function edgeOf(x: number, width: number): "left" | "right" | null {
	if (x < EDGE) return "left";
	if (x > width - EDGE) return "right";
	return null;
}
