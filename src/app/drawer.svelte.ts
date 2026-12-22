import { Tween } from "svelte/motion";
import { textScale } from "./layout.svelte";
import type { Router, Side } from "./router.svelte";

/** Movement before a touch counts as a direction. */
const SLOP = 10;
/** A flick is at least this fast (px/ms) and this long, and ends while still moving. */
const FLICK = { speed: 0.4, distance: 30, pause: 100 };

/** The right one is full of details, so it takes the whole screen. */
const drawerWidth = (side: Side) => (side === "right" ? window.innerWidth : Math.min(window.innerWidth * 0.86, 320 * textScale()));

/** Leaves the touch to whatever already uses it. */
function taken(target: EventTarget | null): boolean {
	if (!(target instanceof Element) || target.closest("dialog, [popover], input[type=range], [data-drag]")) return true;
	if (!window.getSelection()?.isCollapsed) return true;
	for (let e: Element | null = target; e && e !== document.body; e = e.parentElement) {
		if (e.scrollWidth > e.clientWidth && /auto|scroll/.test(getComputedStyle(e).overflowX)) return true;
	}
	return false;
}

/** Drawers that follow the finger. `can` says whether a side has anything to show. */
export function createDrawers(router: Router, enabled: () => boolean, can: (side: Side) => boolean) {
	const still = window.matchMedia("(prefers-reduced-motion: reduce)");
	const position = new Tween(0, { duration: 0 });
	let side = $state<Side | null>(null);
	let touch: { x: number; y: number; from: number; side: Side | null; width: number; lastX: number; lastAt: number; speed: number } | null = null;

	function glide(open: boolean) {
		const moving = side;
		void position.set(open ? 1 : 0, { duration: still.matches ? 0 : 180 }).then(() => {
			if (!open && !touch && !router.drawer && side === moving) side = null;
		});
	}
	$effect(() => {
		const wanted = router.drawer;
		if (wanted) side = wanted;
		if (!touch) glide(wanted !== null);
	});

	function release(e: TouchEvent) {
		const last = touch;
		touch = null;
		if (!last?.side) return;
		const moved = last.side;
		const flick = Math.abs(last.speed) > FLICK.speed && Math.abs(last.lastX - last.x) > FLICK.distance && e.timeStamp - last.lastAt < FLICK.pause;
		const open = flick ? last.speed > 0 === (moved === "left") : position.current > 0.5;
		if (open === (router.drawer !== null)) glide(open);
		else if (open) router.openDrawer(moved);
		else router.closeDrawer();
	}

	return {
		get side() {
			return side;
		},
		/** 0 is hidden, 1 is fully out. */
		get position() {
			return position.current;
		},
		ontouchstart(e: TouchEvent) {
			if (e.touches.length > 1) return release(e);
			if (!enabled() || taken(e.target)) return;
			const { clientX: x, clientY: y } = e.touches[0];
			touch = { x, y, from: 0, side: null, width: 0, lastX: x, lastAt: e.timeStamp, speed: 0 };
		},
		ontouchmove(e: TouchEvent) {
			if (!touch) return;
			const { clientX: x, clientY: y } = e.touches[0];
			const dx = x - touch.x;
			if (!touch.side) {
				const dy = Math.abs(y - touch.y);
				if (Math.max(Math.abs(dx), dy) < SLOP) return;
				const next = router.drawer ?? (dx > 0 ? "left" : "right");
				if (dy >= Math.abs(dx) || !can(next)) {
					touch = null;
					return;
				}
				side = touch.side = next;
				touch.from = router.drawer ? 1 : 0;
				touch.width = drawerWidth(next);
			}
			const elapsed = e.timeStamp - touch.lastAt;
			if (elapsed > 0) touch.speed = (x - touch.lastX) / elapsed;
			touch.lastX = x;
			touch.lastAt = e.timeStamp;
			const moved = (touch.side === "left" ? dx : -dx) / touch.width;
			void position.set(Math.min(1, Math.max(0, touch.from + moved)), { duration: 0 });
		},
		ontouchend: release,
		ontouchcancel: release,
	};
}
