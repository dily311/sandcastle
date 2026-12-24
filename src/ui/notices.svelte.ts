import { explain } from "$/i18n/errors";

interface Toast {
	id: number;
	text: string;
	detail: string;
	/** News instead of trouble. Goes away by itself. */
	info?: boolean;
}

let serial = 0;
export const toasts = $state<Toast[]>([]);

/** Errors stay until dismissed. The detail carries the backend's code. */
export function showError(text: string, error?: unknown) {
	const detail = error === undefined ? "" : explain(error);
	if (!toasts.some(x => x.text === text && x.detail === detail)) toasts.push({ id: ++serial, text, detail });
}
export function showInfo(text: string) {
	const id = ++serial;
	toasts.push({ id, text, detail: "", info: true });
	setTimeout(() => dismiss(id), 5000);
}
export function dismiss(id: number) {
	const at = toasts.findIndex(x => x.id === id);
	if (at >= 0) toasts.splice(at, 1);
}
