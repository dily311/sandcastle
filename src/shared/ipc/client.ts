import type { AppErrorResponse_Serialize, ErrorCode } from "$/ipc/bindings";
import { tr } from "$/lib/utils/i18n";
import { logs } from "$shared/stores/log.svelte";
import { toasts } from "$shared/stores/toast.svelte";

const $_ = tr;

export { commands } from "$/ipc/bindings";

export class AppError extends Error {
	readonly code: ErrorCode | "UNKNOWN";
	readonly category: string;
	readonly retryable: boolean;
	readonly details?: unknown;

	constructor(r: {
		code: ErrorCode | "UNKNOWN";
		category: string;
		message: string;
		retryable: boolean;
		details?: unknown;
	}) {
		super(r.message);
		this.name = "AppError";
		this.code = r.code;
		this.category = r.category;
		this.retryable = r.retryable;
		this.details = r.details;
	}
}

function isResponse(e: unknown): e is AppErrorResponse_Serialize {
	return typeof e === "object" && e !== null && "code" in e && "message" in e && "category" in e;
}

export function toAppError(e: unknown): AppError {
	if (e instanceof AppError) return e;
	if (isResponse(e)) return new AppError(e);
	if (typeof e === "string") {
		try {
			const parsed: unknown = JSON.parse(e);
			if (isResponse(parsed)) return new AppError(parsed);
		} catch {
			// keep raw string
		}
		return new AppError({
			code: "UNKNOWN",
			category: "INTERNAL",
			message: e || $_("common.unknownError"),
			retryable: false,
		});
	}
	if (e instanceof Error) {
		return new AppError({
			code: "UNKNOWN",
			category: "INTERNAL",
			message: e.message || $_("common.unknownError"),
			retryable: false,
		});
	}
	return new AppError({
		code: "UNKNOWN",
		category: "INTERNAL",
		message: $_("common.unknownError"),
		retryable: false,
	});
}

export interface CallOptions {
	silent?: boolean;
	source?: string;
}

export async function call<T>(promise: Promise<T>, opts: CallOptions = {}): Promise<T> {
	try {
		return await promise;
	} catch (e) {
		const err = toAppError(e);
		logs.error(opts.source ?? "ipc", `${err.code} · ${err.message}`, err.details);
		if (!opts.silent) {
			toasts.show({
				tone: "error",
				message: err.message,
				detail: err.code !== "UNKNOWN" ? err.code : undefined,
				log: false,
			});
		}
		throw err;
	}
}
