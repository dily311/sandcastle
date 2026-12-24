import { rem } from "./screen";

const HOLD = 450;
/** A finger held down in one place. The lift that ends it is not a press. */
export const held = (run: (x: number, y: number) => void) => (element: HTMLElement) => {
	let timer: ReturnType<typeof setTimeout> | undefined;
	let from = { x: 0, y: 0 };
	let done = false;
	const stop = () => clearTimeout(timer);
	const start = (e: PointerEvent) => {
		done = false;
		if (e.pointerType === "mouse") return;
		from = { x: e.clientX, y: e.clientY };
		stop();
		timer = setTimeout(() => {
			done = true;
			run(from.x, from.y);
		}, HOLD);
	};
	const move = (e: PointerEvent) => Math.hypot(e.clientX - from.x, e.clientY - from.y) > rem() / 2 && stop();
	const click = (e: MouseEvent) => {
		if (!done) return;
		done = false;
		e.preventDefault();
		e.stopPropagation();
	};
	const menu = (e: Event) => done && e.preventDefault();
	element.addEventListener("pointerdown", start);
	element.addEventListener("pointermove", move);
	element.addEventListener("pointerup", stop);
	element.addEventListener("pointercancel", stop);
	element.addEventListener("click", click, true);
	element.addEventListener("contextmenu", menu);
	return () => {
		stop();
		element.removeEventListener("pointerdown", start);
		element.removeEventListener("pointermove", move);
		element.removeEventListener("pointerup", stop);
		element.removeEventListener("pointercancel", stop);
		element.removeEventListener("click", click, true);
		element.removeEventListener("contextmenu", menu);
	};
};
