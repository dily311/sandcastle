import { tick } from "svelte";

/** Reordering a list, or a row when `across`, by a grip, with a pointer or the arrow keys. `move` runs as things pass each other, `done` once at the end. */
export function createSorting(move: (from: number, to: number) => void, done: () => void, across = false) {
	let held = $state<number | null>(null);
	let list: HTMLElement | undefined;

	function onmove(e: PointerEvent) {
		if (held === null || !list) return;
		const rows = [...list.children].map(row => row.getBoundingClientRect());
		let to = rows.findIndex(box => across ? e.clientX < box.left + box.width / 2 : e.clientY < box.top + box.height / 2);
		if (to < 0) to = rows.length - 1;
		else if (to > held) to -= 1;
		if (to === held) return;
		move(held, to);
		held = to;
	}
	function drop() {
		window.removeEventListener("pointermove", onmove);
		window.removeEventListener("pointerup", drop);
		window.removeEventListener("pointercancel", drop);
		if (held === null) return;
		held = null;
		done();
	}
	return {
		get held() {
			return held;
		},
		list: (element: HTMLElement) => void (list = element),
		grip: (i: number) => ({
			onpointerdown(e: PointerEvent) {
				if (e.button !== 0) return;
				e.preventDefault();
				held = i;
				window.addEventListener("pointermove", onmove);
				window.addEventListener("pointerup", drop);
				window.addEventListener("pointercancel", drop);
			},
			async onkeydown(e: KeyboardEvent) {
				const to = { ArrowUp: i - 1, ArrowDown: i + 1 }[e.key];
				if (to === undefined) return;
				e.preventDefault();
				if (!list || to < 0 || to >= list.children.length) return;
				move(i, to);
				done();
				await tick();
				list.children[to]?.querySelector<HTMLElement>("[data-grip]")?.focus();
			},
		}),
	};
}
export function moved<T>(rows: readonly T[], from: number, to: number): T[] {
	const next = [...rows];
	next.splice(to, 0, ...next.splice(from, 1));
	return next;
}
