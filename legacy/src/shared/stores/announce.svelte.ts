// 화면 읽기 프로그램에 한 번 알리기 (5-C-3-5, 정식 릴리스 기준 Q6 ⑤).
// AppShell의 보이지 않는 aria-live 영역이 이 글을 읽는다. 받는 중인 조각마다가 아니라 끝났을 때 한 번만 부른다.
export const announcer = $state({ text: "" });

let timer: ReturnType<typeof setTimeout> | undefined;

export function announce(text: string) {
	// 같은 글을 다시 알릴 수 있게 비웠다가 넣는다 (aria-live는 바뀐 것만 읽음)
	announcer.text = "";
	clearTimeout(timer);
	timer = setTimeout(() => (announcer.text = text), 50);
}
