import { marked } from "marked";
import type { CardNodeV1 as Node } from "$/lib/bindings";

const tones: Record<string, string> = { common: "gray", uncommon: "green", rare: "blue", epic: "purple", legendary: "yellow", paper: "paper", good: "green", success: "green", info: "blue", warning: "yellow", danger: "red", bad: "red", green: "green", blue: "blue", purple: "purple", yellow: "yellow", gold: "yellow", red: "red" };
/** The model names a tone. Only known names look like anything. */
export const toneOf = (tone: string | undefined) => tones[tone?.trim().toLowerCase() ?? ""] ?? "gray";

/** Display regexes of SillyTavern cards turn text into whole pieces of HTML. */
export const isPage = (text: string) => /<(div|style|table|details|section|article|center|font|figure|svg|ul|h[1-6])\b[^>]*>/i.test(text);

/** The page such a text makes. The HTML may stand in a code block, and Markdown around it still counts. */
export const pageOf = (text: string): string => marked.parse(text.replace(/```(?:html|xml)?\s*\n([\s\S]*?)```/g, (whole, inside: string) => (isPage(inside) ? `\n\n${inside.replace(/\n\s*\n/g, "\n")}\n\n` : whole)), { gfm: true, breaks: true, async: false });

export const choicesOf = (nodes: Node[]): string[] => nodes.flatMap(n => (n.kind === "choice" ? [n.text] : choicesOf(n.children)));
/** Which choice the next words of the person were, if they were one. */
export const chosenOf = (nodes: Node[], answer: string | null) => choicesOf(nodes).find(c => c.trim() === answer?.trim()) ?? null;
