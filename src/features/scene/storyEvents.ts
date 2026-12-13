const listeners = new Set<() => void>();

/** 이야기 목록이 바뀌면(만들기·지우기·이름·고정) 알린다. 캐릭터 페이지의 대화 목록이 같이 바뀌게 */
export function onStoriesChange(listener: () => void): () => void {
	listeners.add(listener);
	return () => listeners.delete(listener);
}

export function storiesChanged() {
	for (const listener of listeners) listener();
}
