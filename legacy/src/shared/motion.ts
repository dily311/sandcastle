// 움직임 줄이기 (5-C-3-3, 정식 릴리스 기준 Q6 ④): 운영체제의 "움직임 줄이기"를 따른다.
// CSS 시간 변수(--duration)는 tokens.css가 0으로 바꾸지만, svelte 전환(fade·fly)은 JS로 돌아서 그 설정을 모른다.
// 화면은 svelte/transition 대신 여기 것을 쓴다 — 설정이 켜져 있으면 시간이 0이라 바로 나타나고 사라진다.
import { fade as svelteFade, fly as svelteFly, type FadeParams, type FlyParams, type TransitionConfig } from "svelte/transition";

export function reducedMotion(): boolean {
	return typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function fade(node: Element, params: FadeParams = {}): TransitionConfig {
	return svelteFade(node, reducedMotion() ? { ...params, duration: 0, delay: 0 } : params);
}

export function fly(node: Element, params: FlyParams = {}): TransitionConfig {
	return svelteFly(node, reducedMotion() ? { ...params, duration: 0, delay: 0 } : params);
}
