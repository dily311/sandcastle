export type InvokeHandler = (cmd: string, args?: Record<string, unknown>) => unknown | Promise<unknown>;

export interface RecordedInvoke {
	cmd: string;
	args: Record<string, unknown> | undefined;
}

export interface MockInvokeController {
	calls: RecordedInvoke[];
	emitEvent(event: string, payload?: unknown): void;
	restore(): void;
}

type CallbackFn = (payload: unknown) => void;

type TauriInternals = {
	invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
	convertFileSrc?: (filePath: string, protocol?: string) => string;
	transformCallback?: (callback?: CallbackFn, once?: boolean) => number;
	unregisterCallback?: (id: number) => void;
};

type TauriEventInternals = {
	unregisterListener?: (event: string, eventId: number) => void;
};

function internals(): TauriInternals {
	const w = window as unknown as { __TAURI_INTERNALS__?: TauriInternals };
	if (!w.__TAURI_INTERNALS__) w.__TAURI_INTERNALS__ = {};
	return w.__TAURI_INTERNALS__;
}

function eventInternals(): TauriEventInternals {
	const w = window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventInternals };
	if (!w.__TAURI_EVENT_PLUGIN_INTERNALS__) w.__TAURI_EVENT_PLUGIN_INTERNALS__ = {};
	return w.__TAURI_EVENT_PLUGIN_INTERNALS__;
}

export function installInvokeMock(
	handlers: Record<string, (args?: Record<string, unknown>) => unknown | Promise<unknown>> | InvokeHandler,
): MockInvokeController {
	const target = internals();
	const evtTarget = eventInternals();
	const prevInvoke = target.invoke;
	const prevConvertFileSrc = target.convertFileSrc;
	const prevTransform = target.transformCallback;
	const prevUnregister = target.unregisterCallback;
	const prevUnregisterListener = evtTarget.unregisterListener;

	const calls: RecordedInvoke[] = [];
	const callbacks = new Map<number, { fn: CallbackFn; once: boolean }>();
	const listeners = new Map<string, Map<number, number>>();
	let nextCallbackId = 1;
	let nextEventId = 1;

	function removeListener(event: string, eventId: number) {
		const byId = listeners.get(event);
		if (!byId) return;
		const cbId = byId.get(eventId);
		byId.delete(eventId);
		if (byId.size === 0) listeners.delete(event);
		if (cbId !== undefined) callbacks.delete(cbId);
	}

	function emitEvent(event: string, payload?: unknown) {
		const byId = listeners.get(event);
		if (!byId) return;
		for (const [eventId, cbId] of [...byId.entries()]) {
			const entry = callbacks.get(cbId);
			if (!entry) continue;
			if (entry.once) removeListener(event, eventId);
			entry.fn({ event, id: eventId, payload });
		}
	}

	target.convertFileSrc = (filePath: string, protocol = "asset") =>
		`${protocol}://localhost/${encodeURIComponent(filePath)}`;

	target.transformCallback = (callback?: CallbackFn, once = false) => {
		const id = nextCallbackId++;
		if (callback) callbacks.set(id, { fn: callback, once });
		return id;
	};

	target.unregisterCallback = (id: number) => {
		callbacks.delete(id);
	};

	evtTarget.unregisterListener = (event: string, eventId: number) => {
		removeListener(event, eventId);
	};

	target.invoke = async (cmd: string, args?: Record<string, unknown>) => {
		if (cmd === "plugin:event|listen") {
			const event = String(args?.event ?? "");
			const handlerId = Number(args?.handler ?? 0);
			const eventId = nextEventId++;
			let byId = listeners.get(event);
			if (!byId) {
				byId = new Map();
				listeners.set(event, byId);
			}
			byId.set(eventId, handlerId);
			return eventId;
		}
		if (cmd === "plugin:event|unlisten") {
			removeListener(String(args?.event ?? ""), Number(args?.eventId ?? 0));
			return null;
		}
		if (cmd === "plugin:event|emit" || cmd === "plugin:event|emit_to") {
			emitEvent(String(args?.event ?? ""), args?.payload);
			return null;
		}

		calls.push({ cmd, args });
		if (typeof handlers === "function") {
			return await handlers(cmd, args);
		}
		const fn = handlers[cmd];
		if (!fn) {
			throw {
				code: "INTERNAL_ERROR",
				category: "INTERNAL",
				message: `Unmocked Tauri command: ${cmd}`,
				retryable: false,
			};
		}
		return await fn(args);
	};

	return {
		calls,
		emitEvent,
		restore() {
			callbacks.clear();
			listeners.clear();
			if (prevInvoke) target.invoke = prevInvoke;
			else delete target.invoke;
			if (prevConvertFileSrc) target.convertFileSrc = prevConvertFileSrc;
			else delete target.convertFileSrc;
			if (prevTransform) target.transformCallback = prevTransform;
			else delete target.transformCallback;
			if (prevUnregister) target.unregisterCallback = prevUnregister;
			else delete target.unregisterCallback;
			if (prevUnregisterListener) evtTarget.unregisterListener = prevUnregisterListener;
			else delete evtTarget.unregisterListener;
		},
	};
}
