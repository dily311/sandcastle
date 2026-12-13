import { fade as svelteFade, fly as svelteFly, type FadeParams, type FlyParams, type TransitionConfig } from "svelte/transition";

export function reducedMotion(): boolean {
	return typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function canAnimate(node: Element): boolean {
	return typeof (node as Element & { animate?: unknown }).animate === "function";
}

export function fade(node: Element, params: FadeParams = {}): TransitionConfig {
	if (!canAnimate(node)) return { duration: 0 };
	return svelteFade(node, reducedMotion() ? { ...params, duration: 0, delay: 0 } : params);
}

export function fly(node: Element, params: FlyParams = {}): TransitionConfig {
	if (!canAnimate(node)) return { duration: 0 };
	return svelteFly(node, reducedMotion() ? { ...params, duration: 0, delay: 0 } : params);
}
