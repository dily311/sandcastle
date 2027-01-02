import type { LinkTransferStageV1 } from "$/lib/bindings";

export function formatBytes(raw: number | string): string {
	const value = typeof raw === "string" ? Number(raw) : raw;
	if (!Number.isFinite(value) || value <= 0) return "0 B";
	const units = ["B", "KB", "MB", "GB", "TB"];
	let size = value;
	let unit = 0;
	while (size >= 1024 && unit < units.length - 1) {
		size /= 1024;
		unit++;
	}
	return unit === 0 ? `${Math.round(size)} B` : `${size.toFixed(size >= 100 ? 0 : 1)} ${units[unit]}`;
}

export function progressPercent(committedOffset: string, byteLen: string): number {
	const total = Number(byteLen);
	const done = Number(committedOffset);
	if (!Number.isFinite(total) || total <= 0 || !Number.isFinite(done) || done <= 0) return 0;
	return Math.min(100, Math.round((done / total) * 100));
}

export function isTerminalStage(stage: LinkTransferStageV1): boolean {
	return stage === "committed" || stage === "failed" || stage === "cancelled";
}

export function isCancellableStage(stage: LinkTransferStageV1): boolean {
	return !isTerminalStage(stage) && stage !== "approved" && stage !== "restoring" && stage !== "finalizing";
}

export function formatCountdown(expiresAtMs: string, nowMs: number): { expired: boolean; text: string } {
	const expiresAt = Number(expiresAtMs) || 0;
	const remaining = Math.max(0, Math.ceil((expiresAt - nowMs) / 1000));
	const expired = expiresAt > 0 && remaining <= 0;
	const text = `${Math.floor(remaining / 60)}:${String(remaining % 60).padStart(2, "0")}`;
	return { expired, text };
}
