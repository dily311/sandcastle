export function moveItem<T>(list: readonly T[], from: number, to: number): T[] {
	if (from === to || from < 0 || from >= list.length || to < 0 || to >= list.length) return [...list];
	const next = [...list];
	const [x] = next.splice(from, 1);
	next.splice(to, 0, x);
	return next;
}

let groups = 0;

export class Sortable {
	from = $state<number | null>(null);
	over = $state<number | null>(null);
	enabled = $state(true);
	private group = `s${++groups}`;

	constructor(private onmove: (from: number, to: number) => void) {}

	handle(i: number) {
		return {
			style: "touch-action: none",
			onpointerdown: (e: PointerEvent) => {
				if (!this.enabled || e.pointerType === "mouse") return;
				e.preventDefault();
				this.from = i;
				this.over = i;
				const move = (ev: PointerEvent) => {
					const el = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>(`[data-sort-group="${this.group}"]`);
					const at = el?.dataset.sortIndex;
					if (at !== undefined) this.over = Number(at);
				};
				const end = (ev: PointerEvent) => {
					window.removeEventListener("pointermove", move);
					window.removeEventListener("pointerup", end);
					window.removeEventListener("pointercancel", end);
					const from = this.from;
					const to = this.over;
					this.from = this.over = null;
					if (ev.type === "pointerup" && from !== null && to !== null && from !== to) this.onmove(from, to);
				};
				window.addEventListener("pointermove", move);
				window.addEventListener("pointerup", end);
				window.addEventListener("pointercancel", end);
			},
		};
	}

	item(i: number) {
		return {
			"data-sort-group": this.group,
			"data-sort-index": i,
			draggable: this.enabled,
			ondragstart: (e: DragEvent) => {
				if (!this.enabled) return;
				if ((e.target as Element | null)?.closest?.("input, textarea, [contenteditable]")) return e.preventDefault();
				this.from = i;
				e.dataTransfer?.setData("text/plain", String(i));
				if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
			},
			ondragover: (e: DragEvent) => {
				if (this.from === null) return;
				e.preventDefault();
				if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
				this.over = i;
			},
			ondragleave: () => {
				if (this.over === i) this.over = null;
			},
			ondrop: (e: DragEvent) => {
				e.preventDefault();
				const from = this.from;
				this.from = this.over = null;
				if (from !== null && from !== i) this.onmove(from, i);
			},
			ondragend: () => {
				this.from = this.over = null;
			},
		};
	}
}
