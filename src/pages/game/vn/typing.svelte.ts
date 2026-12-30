import { letters } from "./vnParser";

const LETTER_MS = 24;

/** Shows words letter by letter. `key` tells one line from another with the same words. */
export function createTyping(text: () => string, key: () => string) {
	let count = $state(0);
	let timer: ReturnType<typeof setInterval> | undefined;
	const all = $derived(letters(text()));
	const still = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
	const whole = $derived(key());
	$effect(() => {
		void whole;
		const length = all.length;
		count = still() ? length : 0;
		clearInterval(timer);
		if (count < length)
			timer = setInterval(() => {
				count++;
				if (count >= length) clearInterval(timer);
			}, LETTER_MS);
		return () => clearInterval(timer);
	});
	return {
		get shown() {
			return all.slice(0, count).join("");
		},
		get done() {
			return count >= all.length;
		},
		finish() {
			clearInterval(timer);
			count = all.length;
		},
	};
}
