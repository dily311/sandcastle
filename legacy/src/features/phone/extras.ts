// 폰 메신저 부가 기능의 글 줄 (5-K, ADR-039). 백엔드 phone_extras.rs와 같은 모양
import type { Message } from "$ipc/bindings";

/** `<transfer amount="30000" memo="…"/>` (AI 기록에 붙는 status는 무시) */
const TRANSFER = /^<transfer\s+amount="(\d+)"(?:\s+memo="([^"]*)")?(?:\s+status="\w+")?\s*\/>$/;

export type Transfer = { amount: number; memo: string };

export function parseTransfer(line: string): Transfer | null {
	const m = TRANSFER.exec(line.trim());
	return m ? { amount: Number(m[1]), memo: m[2] ?? "" } : null;
}

/** 말풍선 줄의 글(JSON) → 송금 */
export function transferOf(text: string): Transfer | null {
	try {
		const v = JSON.parse(text) as Transfer;
		return typeof v.amount === "number" ? v : null;
	} catch {
		return null;
	}
}

/** 보낼 송금 줄 (메모의 큰따옴표는 작은따옴표로) */
export function transferLine(amount: number, memo: string): string {
	const a = Math.max(1, Math.min(1_000_000_000, Math.round(amount)));
	const m = memo.trim().replace(/"/g, "'").slice(0, 40);
	return m ? `<transfer amount="${a}" memo="${m}"/>` : `<transfer amount="${a}"/>`;
}

export type TransferStatus = "pending" | "accepted" | "returned";

export function transferStatus(msg: Message | undefined): TransferStatus {
	const s = (msg?.meta as { transfer?: { status?: string } } | null | undefined)?.transfer?.status;
	return s === "accepted" || s === "returned" ? s : "pending";
}
