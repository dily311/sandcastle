import { rem } from "./screen";

/** Pulls a sheet down by its handle. Far enough lets it go. */
export const pull = (sheet: () => HTMLElement | undefined, close: () => void, far = 3) => ({
	onpointerdown(start: PointerEvent) {
		const handle = start.currentTarget as HTMLElement;
		const panel = sheet();
		if (!panel || (start.target as Element).closest("button, input")) return;
		handle.setPointerCapture?.(start.pointerId);
		let by = 0;
		const move = (e: PointerEvent) => {
			by = Math.max(0, e.clientY - start.clientY);
			panel.style.translate = `0 ${by}px`;
			panel.style.transition = "none";
		};
		const stop = () => {
			handle.removeEventListener("pointermove", move);
			panel.style.removeProperty("transition");
			if (by >= far * rem()) close();
			else panel.style.removeProperty("translate");
		};
		handle.addEventListener("pointermove", move);
		handle.addEventListener("pointerup", stop, { once: true });
		handle.addEventListener("pointercancel", stop, { once: true });
	},
});
