// 나눠 그리기 (1-K-3, Q7): 긴 목록은 처음 몇 개만 그리고, 끝 표시가 보이거나 "더 보기"를 누르면 더 그린다.
// 데이터는 그대로 두고 그리는 수만 줄인다 — 찾기·거르기·전체 선택은 전체 목록을 그대로 쓴다.
// 거르기·정렬·찾기가 바뀌면 reset()으로 처음부터.
export const PAGE_BATCH = 60;

export class Pager {
	limit = $state(PAGE_BATCH);
	readonly batch: number;
	constructor(batch = PAGE_BATCH) {
		this.batch = batch;
		this.limit = batch;
	}
	reset() {
		this.limit = this.batch;
	}
	more() {
		this.limit += this.batch;
	}
	take<T>(list: readonly T[]): T[] {
		return list.slice(0, this.limit);
	}
}
