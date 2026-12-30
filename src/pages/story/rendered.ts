import { marked } from "marked";
import type { CardNodeV1 as Node } from "$/lib/bindings";

const tones: Record<string, string> = { common: "gray", uncommon: "green", rare: "blue", epic: "purple", legendary: "yellow", paper: "paper", good: "green", success: "green", info: "blue", warning: "yellow", danger: "red", bad: "red", green: "green", blue: "blue", purple: "purple", yellow: "yellow", gold: "yellow", red: "red" };
/** The model names a tone. Only known names look like anything. */
export const toneOf = (tone: string | undefined) => tones[tone?.trim().toLowerCase() ?? ""] ?? "gray";

/** Display regexes of SillyTavern cards turn text into whole pieces of HTML. */
export const isPage = (text: string) => /<(div|style|table|details|section|article|center|font|figure|svg|ul|h[1-6])\b[^>]*>/i.test(text);

/** The page such a text makes. The HTML may stand in a code block, and Markdown around it still counts. */
export const pageOf = (text: string): string => marked.parse(text.replace(/```(?:html|xml)?\s*\n([\s\S]*?)```/g, (whole, inside: string) => (isPage(inside) ? `\n\n${inside.replace(/\n\s*\n/g, "\n")}\n\n` : whole)), { gfm: true, breaks: true, async: false });

export interface Transfer {
	amount: number;
	memo: string;
	/** Given when it answers money that came from the other one. */
	status: "accepted" | "returned" | null;
}
export interface Part {
	words?: string;
	sticker?: { pack: string; label: string };
	transfer?: Transfer;
	/** How long a finished call was. Empty when nobody picked up. */
	call?: string;
}
/** Splits words at what is sent on the phone: `<sticker>Pack/name</sticker>`, `<transfer amount="1000">memo</transfer>`, `<call>3:12</call>`. */
export function partsOf(text: string): Part[] {
	return text
		.split(/(<sticker>[^<]*<\/sticker>|<transfer\b[^>]*\/>|<transfer\b[^>]*>[^<]*<\/transfer>|<call>[^<]*<\/call>)/i)
		.filter(part => part.trim())
		.map(part => {
			const sticker = /^<sticker>\s*([^/<]+)\/([^<]+?)\s*<\/sticker>$/i.exec(part);
			if (sticker) return { sticker: { pack: sticker[1].trim(), label: sticker[2] } };
			const call = /^<call>([^<]*)<\/call>$/i.exec(part);
			if (call) return { call: call[1].trim() };
			const transfer = /^<transfer\b([^>]*?)\/?>([^<]*)/i.exec(part);
			const amount = Number(/amount=["']?([\d,]+)/i.exec(transfer?.[1] ?? "")?.[1].replaceAll(",", ""));
			if (!transfer || !(amount > 0)) return { words: part };
			const status = /status=["']?(accepted|returned)/i.exec(transfer[1])?.[1].toLowerCase() as "accepted" | "returned" | undefined;
			return { transfer: { amount, memo: transfer[2].trim(), status: status ?? null } };
		});
}
export const transferText = ({ amount, memo, status }: Transfer) => `<transfer amount="${amount}"${status ? ` status="${status}"` : ""}>${memo.replace(/[<>]/g, "")}</transfer>`;
export const transfersIn = (text: string) => partsOf(text).flatMap(p => p.transfer ?? []);
export interface Sticker {
	label: string;
	description: string;
	blobSha256: string;
}
export function stickersOf(pack: { dataJson: string }): Sticker[] {
	try {
		const { stickers } = JSON.parse(pack.dataJson);
		return Array.isArray(stickers) ? stickers.filter(s => typeof s?.label === "string" && typeof s.blobSha256 === "string") : [];
	} catch {
		return [];
	}
}

export const choicesOf = (nodes: Node[]): string[] => nodes.flatMap(n => (n.kind === "choice" ? [n.text] : choicesOf(n.children)));
/** Which choice the next words of the person were, if they were one. */
export const chosenOf = (nodes: Node[], answer: string | null) => choicesOf(nodes).find(c => c.trim() === answer?.trim()) ?? null;

export interface Table {
	head: string[] | null;
	rows: string[][];
	/** One for each column. */
	align: ("start" | "center" | "end")[];
	/** What stood beside the rows. */
	rest: string;
}
const cellsOf = (line: string) =>
	line
		.trim()
		.replace(/^\||(?<!\\)\|$/g, "")
		.split(/(?<!\\)\|/)
		.map(cell => cell.trim().replaceAll("\\|", "|"));
/** Reads rows written with `|`. The first is the head when a line of dashes follows it. */
export function tableOf(text: string): Table | null {
	const lines = text.split("\n").filter(line => line.trim());
	const inside = lines.filter(line => line.includes("|"));
	const ruled = inside.findIndex(line => /^[\s|:-]+$/.test(line) && line.includes("-"));
	const rows = inside.filter(line => !(/^[\s|:-]+$/.test(line) && line.includes("-"))).map(cellsOf);
	if (!rows.length) return null;
	const width = Math.max(...rows.map(row => row.length));
	const rule = ruled < 0 ? [] : cellsOf(inside[ruled]);
	const align = Array.from({ length: width }, (_, i) => (/^:.*:$/.test(rule[i] ?? "") ? "center" : (rule[i] ?? "").endsWith(":") ? "end" : "start") as Table["align"][number]);
	const full = rows.map(row => [...row, ...Array<string>(width - row.length).fill("")]);
	return { head: ruled === 1 ? full[0] : null, rows: ruled === 1 ? full.slice(1) : full, align, rest: lines.filter(line => !line.includes("|")).join("\n") };
}
/** How many columns there may be. */
export const columnsOf = (columns: string | undefined) => Math.min(4, Math.max(1, Math.round(Number(columns)) || 2));
