// 옛날 화면처럼 표지와 목차의 그림이 가끔 지지직거려요. 앱이 켜질 때 한 번 불러요. 돌려받은 함수를 부르면 멈춰요.
// 여기서는 때만 정하고(data-burst), 모양은 theme.css가 그려요. 쉬는 동안에는 아무것도 그리지 않아요.
const PICTURES = "[data-theme='terminal'] :is([data-art='chapter'], [data-part='chapter-picture'])";
const KINDS = 3; // theme.css의 [data-burst='1'~'3']
const LENGTH = 640; // 한 번의 길이(ms). theme.css의 움직임보다 조금 길어요
const REST = 2600; // 적어도 이만큼은 쉬어요
const MORE = 9000; // 그 뒤로 더 쉬는 시간. 매번 달라요

export function watchBurst(): () => void {
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  let timer = 0;
  const seen = (picture: HTMLElement) => {
    const box = picture.getBoundingClientRect();
    return box.height > 0 && box.bottom > 0 && box.top < innerHeight && box.left < innerWidth && box.right > 0 && picture.checkVisibility({ visibilityProperty: true });
  };
  const burst = () => {
    if (!document.hidden && !still.matches) {
      for (const picture of document.querySelectorAll<HTMLElement>(PICTURES)) {
        if (!seen(picture)) continue;
        picture.dataset.burst = String(1 + Math.floor(Math.random() * KINDS));
        setTimeout(() => delete picture.dataset.burst, LENGTH);
      }
    }
    timer = window.setTimeout(burst, LENGTH + REST + Math.random() ** 2 * MORE);
  };
  timer = window.setTimeout(burst, REST);
  return () => clearTimeout(timer);
}
