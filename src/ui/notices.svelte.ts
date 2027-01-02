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

/** Error notices linger a little longer so the backend detail can be read. */
export function showError(text: string, error: unknown) {
	const detail = explain(error);
	if (toasts.some(x => x.text === text && x.detail === detail)) return;
	const id = ++serial;
	toasts.push({ id, text, detail });
	setTimeout(() => dismiss(id), 8000);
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
