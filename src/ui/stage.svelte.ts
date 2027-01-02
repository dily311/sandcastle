import { getContext, setContext, untrack } from "svelte";

const KEY = Symbol("stage");
/** A window with several screens in it. What a part of it would open as a window of its own becomes the next screen instead. */
/** `narrow` says that the window itself has the button for going back. */
export function createStage(narrow: () => boolean) {
	let layers = $state.raw<(() => void)[]>([]);
	let place: HTMLElement | undefined;
	return {
		get depth() {
			return layers.length;
		},
		get narrow() {
			return narrow();
		},
		/** Where the next screen lies. */
		hold(element: HTMLElement) {
			place = element;
			return () => void (place = undefined);
		},
		/** Adds a screen. `close` is what its own button for going back does. */
		enter(element: HTMLElement, close: () => void) {
			place?.append(element);
			untrack(() => (layers = [...layers, close]));
			return () => {
				layers = untrack(() => layers).filter(l => l !== close);
				// It was moved away from where the page would look for it.
				element.remove();
			};
		},
		/** Goes back by one screen. */
		back() {
			layers.at(-1)?.();
		},
		/** Leaves every screen, the newest first, so that each can keep what was written in it. */
		clear() {
			for (const close of layers.toReversed()) close();
		},
	};
}
export type Stage = ReturnType<typeof createStage>;
export const provideStage = (stage: Stage) => setContext(KEY, stage);
export const useStage = () => getContext<Stage | undefined>(KEY);
