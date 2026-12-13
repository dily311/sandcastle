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
