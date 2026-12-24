import type { Snippet } from "svelte";

let tools = $state.raw<Snippet | null>(null);
/** The buttons a page adds to the bar over it. */
export const barTools = () => tools;
export function putInBar(next: Snippet) {
	tools = next;
	return () => {
		if (tools === next) tools = null;
	};
}
