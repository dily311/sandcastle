import { get } from "svelte/store";
import { _ } from "svelte-i18n";
import { logs, type LogLevel } from "./log.svelte";

export type ToastTone = "info" | "success" | "warning" | "error";

export interface ToastProgress {
	current?: number;
	total?: number;
	indeterminate?: boolean;
}

export interface Toast {
	id: number;
	tone: ToastTone;
	message: string;
	detail?: string;
	progress?: ToastProgress;
	dismissOnClick?: boolean;
	onDismiss?: () => void;
	action?: { label: string; run: () => void };
	source?: string;
	log?: boolean;
}

const LOG_LEVEL: Record<ToastTone, LogLevel> = { error: "error", warning: "warn", info: "info", success: "info" };

let seq = 0;

class ToastStore {
	items = $state<Toast[]>([]);

	show(t: Omit<Toast, "id">, ms = t.tone === "error" ? 6000 : 3500) {
		if (t.log !== false) logs.add(LOG_LEVEL[t.tone], t.source ?? get(_)("toast.defaultSource"), t.message, t.detail);
		const id = ++seq;
		this.items = [...this.items, { ...t, id }].slice(-4);
		if (ms > 0) setTimeout(() => this.dismiss(id, false), ms);
		return id;
	}

	update(id: number, patch: Partial<Omit<Toast, "id">>): boolean {
		const idx = this.items.findIndex((t) => t.id === id);
		if (idx < 0) return false;
		const next = [...this.items];
		next[idx] = { ...next[idx], ...patch };
		this.items = next;
		return true;
	}

	dismiss(id: number, byUser = false) {
		const target = this.items.find((t) => t.id === id);
		this.items = this.items.filter((t) => t.id !== id);
		if (byUser) target?.onDismiss?.();
	}

	info(message: string) {
		return this.show({ tone: "info", message });
	}
	success(message: string) {
		return this.show({ tone: "success", message });
	}
	error(message: string, detail?: string) {
		return this.show({ tone: "error", message, detail });
	}
}

export const toasts = new ToastStore();
