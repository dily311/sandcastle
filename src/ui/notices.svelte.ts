interface Toast {
	id: number;
	text: string;
	detail: string;
}

let serial = 0;
export const toasts = $state<Toast[]>([]);

/** Errors stay until dismissed. The detail carries the backend's code. */
export function showError(text: string, error: unknown) {
	const known = error && typeof error === "object" && "code" in error && "message" in error;
	const detail = known ? [...new Set([error.code, error.message])].join(" · ") : String(error);
	if (!toasts.some(x => x.text === text && x.detail === detail)) toasts.push({ id: ++serial, text, detail });
}
export function dismiss(id: number) {
	const at = toasts.findIndex(x => x.id === id);
	if (at >= 0) toasts.splice(at, 1);
}
