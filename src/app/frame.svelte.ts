/** What a desktop window can do. Phones and the browser preview have none. */
export interface AppWindow {
	framed: () => Promise<boolean>;
	maximized: () => Promise<boolean>;
	minimize: () => Promise<void>;
	toggleMaximize: () => Promise<void>;
	close: () => Promise<void>;
	onResized: (cb: () => void) => Promise<() => void>;
}

/** Without the system's frame, the page draws the window buttons and leaves them room. */
export function createFrame(window: AppWindow | undefined) {
	let framed = $state(true);
	let maximized = $state(false);
	const show = (next: boolean) => {
		framed = next;
		document.documentElement.toggleAttribute("data-frameless", !next);
	};
	const measure = () => void window?.maximized().then(now => (maximized = now)).catch(() => {});
	void window?.framed().then(show).catch(() => {});
	measure();
	const listening = window?.onResized(measure);
	return {
		window,
		get framed() {
			return framed;
		},
		get maximized() {
			return maximized;
		},
		show,
		destroy() {
			void listening?.then(stop => stop());
			show(true);
		},
	};
}
