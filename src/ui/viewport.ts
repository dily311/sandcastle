export type ViewportState = { near: boolean; priority: "high" | "normal" };
type Listener = (state: ViewportState) => void;
type SharedObserver = { observer: IntersectionObserver; listeners: WeakMap<Element, Listener> };
const observers = new WeakMap<typeof IntersectionObserver, SharedObserver>();

function createObserver(): SharedObserver {
	const listeners = new WeakMap<Element, Listener>();
	const observer = new IntersectionObserver(entries => {
		const x = window.innerWidth / 2;
		const y = window.innerHeight / 2;
		const pending = [];
		for (const entry of entries) {
			const notify = listeners.get(entry.target);
			if (!notify) continue;
			if (!entry.isIntersecting) {
				notify({ near: false, priority: "normal" });
				continue;
			}
			const rect = entry.boundingClientRect;
			const visible = !rect?.width || !rect.height || (rect.bottom > 0 && rect.top < 2 * y && rect.right > 0 && rect.left < 2 * x);
			const distance = rect ? Math.hypot(rect.left + rect.width / 2 - x, rect.top + rect.height / 2 - y) : 0;
			pending.push({ notify, visible, distance });
		}
		pending.sort((a, b) => Number(b.visible) - Number(a.visible) || a.distance - b.distance);
		for (const { notify, visible } of pending) notify({ near: true, priority: visible ? "high" : "normal" });
	}, { rootMargin: "200px" });
	return { observer, listeners };
}

export function observeViewport(node: Element, onChange: Listener): () => void {
	if (typeof IntersectionObserver === "undefined") {
		onChange({ near: true, priority: "high" });
		return () => {};
	}
	let shared = observers.get(IntersectionObserver);
	if (!shared) {
		shared = createObserver();
		observers.set(IntersectionObserver, shared);
	}
	const { observer, listeners } = shared;
	listeners.set(node, onChange);
	observer.observe(node);
	return () => {
		listeners.delete(node);
		observer.unobserve(node);
	};
}
