// 옛날 화면처럼 표지와 목차의 그림이 가끔 지지직거려요. 앱이 켜질 때 한 번 불러요. 돌려받은 함수를 부르면 멈춰요.
// 여기서는 때만 정하고(data-burst), 모양은 theme.css가 그려요. 쉬는 동안에는 아무것도 그리지 않아요.
// 페이지 전체(<html>)가 터미널 테마일 때만 돌아요. 테마 고르기의 미리보기 카드는 세지 않아요.
const PICTURES = ":is([data-art='chapter'], [data-part='chapter-picture'])";
const KINDS = 3; // theme.css의 [data-burst='1'~'3']
const LENGTH = 640; // 한 번의 길이(ms). theme.css의 움직임보다 조금 길어요
const REST = 2600; // 적어도 이만큼은 쉬어요
const MORE = 9000; // 그 뒤로 더 쉬는 시간. 매번 달라요

export function watchBurst(root: HTMLElement = document.documentElement): () => void {
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  let timer = 0;
  const clearing = new Map<HTMLElement, number>();
  const seen = (picture: HTMLElement) => {
    const box = picture.getBoundingClientRect();
    return box.height > 0 && box.bottom > 0 && box.top < innerHeight && box.left < innerWidth && box.right > 0 && picture.checkVisibility({ visibilityProperty: true });
  };
  const calm = (picture: HTMLElement) => {
    clearTimeout(clearing.get(picture));
    clearing.delete(picture);
    delete picture.dataset.burst;
  };
  const burst = () => {
    if (!document.hidden && !still.matches) {
      for (const picture of root.querySelectorAll<HTMLElement>(PICTURES)) {
        if (!seen(picture)) continue;
        clearTimeout(clearing.get(picture));
        picture.dataset.burst = String(1 + Math.floor(Math.random() * KINDS));
        clearing.set(picture, window.setTimeout(() => calm(picture), LENGTH));
      }
    }
    timer = window.setTimeout(burst, LENGTH + REST + Math.random() ** 2 * MORE);
  };
  const stop = () => {
    clearTimeout(timer);
    timer = 0;
    for (const picture of [...clearing.keys()]) calm(picture);
  };
  const follow = () => {
    if (root.dataset.theme !== 'terminal') stop();
    else if (!timer) timer = window.setTimeout(burst, REST);
  };
  const watching = new MutationObserver(follow);
  watching.observe(root, { attributes: true, attributeFilter: ['data-theme'] });
  follow();
  return () => {
    watching.disconnect();
    stop();
  };
}
