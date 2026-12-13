export type InvokeHandler = (cmd: string, args?: Record<string, unknown>) => unknown | Promise<unknown>;

export interface RecordedInvoke {
	cmd: string;
	args: Record<string, unknown> | undefined;
}

export interface MockInvokeController {
	calls: RecordedInvoke[];
	restore(): void;
}

type TauriInternals = {
	invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
	convertFileSrc?: (filePath: string, protocol?: string) => string;
};

function internals(): TauriInternals {
	const w = window as unknown as { __TAURI_INTERNALS__?: TauriInternals };
	if (!w.__TAURI_INTERNALS__) w.__TAURI_INTERNALS__ = {};
	return w.__TAURI_INTERNALS__;
}

export function installInvokeMock(
	handlers: Record<string, (args?: Record<string, unknown>) => unknown | Promise<unknown>> | InvokeHandler,
): MockInvokeController {
	const target = internals();
	const prevInvoke = target.invoke;
	const calls: RecordedInvoke[] = [];

	target.invoke = async (cmd: string, args?: Record<string, unknown>) => {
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
		restore() {
			if (prevInvoke) target.invoke = prevInvoke;
			else delete target.invoke;
		},
	};
}
