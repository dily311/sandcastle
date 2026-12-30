import { untrack } from "svelte";
import { letters } from "./vnParser";

const LETTER_MS = 24;

/** Shows words letter by letter. A line that only grew, as a reply does while it is written, goes on from where it was. */
export function createTyping(text: () => string) {
	let count = $state(0);
	let before = "";
	let timer: ReturnType<typeof setInterval> | undefined;
	const all = $derived(letters(text()));
	const still = () => typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
	$effect(() => {
		const [now, length] = [text(), all.length];
		const grew = before !== "" && now.startsWith(before);
		before = now;
		count = still() ? length : grew ? untrack(() => count) : 0;
		clearInterval(timer);
		if (untrack(() => count) < length)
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
