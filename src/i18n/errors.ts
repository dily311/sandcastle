import { t, type TextKey } from "./index.svelte";

const known: Record<string, TextKey> = {
	SECRET_MISSING: "error.SECRET_MISSING",
	PROVIDER_AUTH_FAILED: "error.PROVIDER_AUTH_FAILED",
	PROVIDER_HTTP_ERROR: "error.PROVIDER_HTTP_ERROR",
	PROVIDER_UNREACHABLE: "error.PROVIDER_UNREACHABLE",
	PROVIDER_STREAM_ERROR: "error.PROVIDER_STREAM_ERROR",
	PROVIDER_PROFILE_NOT_FOUND: "error.PROVIDER_PROFILE_NOT_FOUND",
	PROVIDER_MANUAL_ONLY: "error.PROVIDER_MANUAL_ONLY",
	ROUTINE_UNREADABLE: "error.ROUTINE_UNREADABLE",
	PROFILE_UNREADABLE: "error.PROFILE_UNREADABLE",
	THREAD_NOT_FOUND: "error.THREAD_NOT_FOUND",
	REPLY_UNANSWERED: "error.REPLY_UNANSWERED",
	BACKUP_TOO_LARGE: "error.BACKUP_TOO_LARGE",
	SYNC_TOO_LARGE: "error.SYNC_TOO_LARGE",
	SYNC_OTHER_DEVICE_OUTDATED: "error.SYNC_OTHER_DEVICE_OUTDATED",
	SYNC_THIS_DEVICE_OUTDATED: "error.SYNC_THIS_DEVICE_OUTDATED",
	MEMORY_OFF: "error.MEMORY_OFF",
	SYNC_UNSAFE_PATH: "error.SYNC_UNSAFE_PATH",
	MODEL_UNPRICED: "error.MODEL_UNPRICED",
	BUDGET_EXCEEDED: "error.BUDGET_EXCEEDED",
	CONTEXT_LIMIT_EXCEEDED: "error.CONTEXT_LIMIT_EXCEEDED",
	VALIDATION_ERROR: "error.VALIDATION_ERROR",
	TAVERN_PARSE_ERROR: "error.TAVERN_PARSE_ERROR",
};

export function codeOf(error: unknown): string | null {
	return error && typeof error === "object" && "code" in error && typeof error.code === "string" ? error.code : null;
}
/** What went wrong in words, then the code for the log. */
export function explain(error: unknown): string {
	const code = codeOf(error);
	if (!code) return error instanceof Error ? error.message : String(error);
	if (known[code]) return `${t(known[code])} (${code})`;
	const message = error && typeof error === "object" && "message" in error ? String(error.message) : code;
	return [...new Set([code, message])].join(" · ");
}
