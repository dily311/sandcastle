import { lengthOf, letters, type Unit } from "./vnParser";

/** What the dialogue box holds at once. `at` is where it begins in the letters of the whole entry, and stays true when the box changes its size. */
export type Beat = Unit & { at: number };

/** Whether words fit the box as it is now. */
export type Fits = (text: string) => boolean;

const SENTENCE = /[^.!?…。！？\n]*(?:[.!?…。！？]+["'”’」』)\]]*|\n|$)\s*/g;
const sentences = (text: string) => text.match(SENTENCE)?.filter(Boolean) ?? [];
const words = (text: string) => text.match(/\S+\s*|\s+/g) ?? [];

/** Joins pieces for as long as they fit, and cuts a piece that alone does not. */
function fill(pieces: string[], fits: Fits, cut: (piece: string) => string[]): string[] {
	const out: string[] = [];
	let held = "";
	for (const piece of pieces) {
		if (fits((held + piece).trimEnd())) {
			held += piece;
			continue;
		}
		if (held) out.push(held);
		held = "";
		if (fits(piece.trimEnd())) held = piece;
		else {
			const parts = cut(piece);
			out.push(...parts.slice(0, -1));
			held = parts.at(-1) ?? "";
		}
	}
	if (held) out.push(held);
	return out;
}
const byLetters = (text: string, fits: Fits) => fill(letters(text), fits, letter => [letter]);
const byWords = (text: string, fits: Fits) => fill(words(text), fits, word => byLetters(word, fits));
const split = (text: string, fits: Fits) => (fits(text) ? [text] : fill(sentences(text), fits, sentence => byWords(sentence, fits)));

export function beatsOf(units: Unit[], fits: Fits): Beat[] {
	let at = 0;
	return units.flatMap((unit): Beat[] => {
		if (unit.kind === "card") {
			const beat = { ...unit, at };
			// A picture has no letters, and what comes after it still needs a place of its own.
			at += Math.max(1, lengthOf(unit.text));
			return [beat];
		}
		return split(unit.text, fits).map(text => {
			const beat = { ...unit, text: text.trim(), at };
			at += lengthOf(text);
			return beat;
		});
	});
}
/** The beat that holds a place in the entry. */
export const beatAt = (beats: Beat[], offset: number) => Math.max(0, beats.findLastIndex(beat => beat.at <= offset));

export async function hashOf(body: string): Promise<string> {
	const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(body));
	return Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, "0")).join("");
}
