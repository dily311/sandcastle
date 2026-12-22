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
export function t(key: TextKey, values: Record<string, string> = {}): string {
	const text = (current === "en" ? en : ko)[key];
	return text.replace(/\{(\w+)\}/g, (whole, name: string) => values[name] ?? whole);
}
