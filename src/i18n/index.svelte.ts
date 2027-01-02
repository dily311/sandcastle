import { en } from "./en";
import { ko } from "./ko";

export type Language = "ko" | "en";
export type TextKey = keyof typeof ko;

let current = $state<Language>("ko");

export function setLanguage(language: string) {
	current = language === "en" ? "en" : "ko";
	document.documentElement.lang = current;
}
export function language(): Language {
	return current;
}
const ENDS_IN_CONSONANT = "013678lmnrLMNR";
/** Which form of a Korean particle fits what stands before it: 0 after a vowel, 8 after ㄹ, anything else after another consonant. */
function lastSound(char: string): number {
	const at = char.charCodeAt(0) - 0xac00;
	if (at >= 0 && at < 11172) return at % 28;
	return "178lrLR".includes(char) ? 8 : ENDS_IN_CONSONANT.includes(char) ? 1 : 0;
}
const particles = (text: string) =>
	text.replace(/([\p{L}\p{N}])(["'”’)]*)(을\(를\)|은\(는\)|이\(가\)|와\(과\)|\(으\)로)/gu, (_, before: string, between: string, pair: string) => {
		const sound = lastSound(before);
		const [closed, open] = pair === "와(과)" ? ["과", "와"] : pair === "(으)로" ? ["으로", "로"] : [pair[0], pair[2]];
		return before + between + (sound && !(sound === 8 && pair === "(으)로") ? closed : open);
	});
export function t(key: TextKey, values: Record<string, string> = {}): string {
	const text = (current === "en" ? en : ko)[key];
	const filled = text.replace(/\{(\w+)\}/g, (whole, name: string) => values[name] ?? whole);
	return current === "ko" ? particles(filled) : filled;
}
