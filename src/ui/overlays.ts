/** Open dialogs and popovers, oldest first, so the back button can close the newest one. */
const open: (() => void)[] = [];

export function opened(close: () => void): () => void {
	open.push(close);
	return () => {
		const at = open.lastIndexOf(close);
		if (at >= 0) open.splice(at, 1);
	};
}
export function closeNewest(): boolean {
	const close = open.at(-1);
	close?.();
	return close !== undefined;
}
