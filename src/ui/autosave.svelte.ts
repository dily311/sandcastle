import { onDestroy } from "svelte";

const PAUSE = 700;
/** Runs `save` once `watched` stops changing, and when the part goes away. Leaving a field is not a reliable sign: a closing drawer sends none. */
export function autosave(watched: () => unknown, save: () => unknown) {
	$effect(() => {
		watched();
		const timer = setTimeout(save, PAUSE);
		return () => clearTimeout(timer);
	});
	onDestroy(() => void save());
}
