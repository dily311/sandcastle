// 메모리 탭 번역해서 보기 (M65·M66): 줄거리·조각 요약·장기기억·단기기억을 한 스위치로 내 언어로.
// 카드마다 보이는 글을 알려 두면(register) 스위치를 켤 때 캐시에서 먼저 꺼내고, 없는 것만 차례로 번역한다.
// 번역은 끝까지 뒤에서 돌고 스위치는 보기만 바꾼다 — 그래서 번역 중에 원문으로 돌아가도 단추가 막히지 않는다.
import { untrack } from "svelte";
import { cachedTranslations, translateText } from "$shared/stores/aiTools.svelte";

class MemoryTranslate {
	/** 번역해서 보는 중 */
	show = $state(false);
	/** 뒤에서 번역하는 중 */
	busy = $state(false);
	tr = $state<Record<string, string>>({});
	#sources = new Set<() => string[]>();

	/** 카드가 지금 보이는 글들을 알려 줌 (없어질 때 부를 해제 함수를 돌려줌) */
	register(texts: () => string[]): () => void {
		this.#sources.add(texts);
		if (this.show) void this.fill();
		return () => this.#sources.delete(texts);
	}

	/** 보일 글 (번역해서 보는 중이고 번역이 있으면 번역) */
	text(t: string): string {
		return (this.show && this.tr[t.trim()]) || t;
	}

	/** 카드의 글이 새로 들어왔을 때 (켜져 있으면 그 글도 번역) */
	refresh() {
		// $effect 안에서 불려도 번역 상태를 따라 다시 돌지 않게
		untrack(() => {
			if (this.show) void this.fill();
		});
	}

	toggle() {
		this.show = !this.show;
		if (this.show) void this.fill();
	}

	#texts(): string[] {
		const all: string[] = [];
		for (const f of this.#sources) all.push(...f());
		return [...new Set(all.map((t) => t.trim()).filter(Boolean))];
	}

	/** 캐시에서 먼저, 없는 것만 하나씩 (돌고 있으면 그 줄이 새 글까지 이어서 맡음) */
	async fill() {
		const cached = await cachedTranslations(this.#texts().filter((t) => !this.tr[t]));
		if (Object.keys(cached).length) this.tr = { ...this.tr, ...cached };
		if (this.busy) return;
		this.busy = true;
		try {
			for (;;) {
				const next = this.#texts().find((t) => !this.tr[t]);
				if (!next) break;
				const out = await translateText(next);
				this.tr = { ...this.tr, [next]: out };
			}
		} catch {
			/* 토스트는 call이 띄움 — 번역된 것까지만 보임, 다시 켜면 이어서 */
		} finally {
			this.busy = false;
		}
	}
}

export const memoryTranslate = new MemoryTranslate();
