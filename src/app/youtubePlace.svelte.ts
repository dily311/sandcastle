import { untrack } from "svelte";

/** Rooms that are kept for the video, the newest last. A frame that is moved in the page loads anew, so the video is laid over one instead. */
let rooms = $state.raw<HTMLElement[]>([]);
export const youtubePlace = {
	get slot() {
		return rooms.at(-1) ?? null;
	},
};
export function holdYoutube(element: HTMLElement) {
	untrack(() => (rooms = [...rooms, element]));
	return () => {
		rooms = untrack(() => rooms).filter(room => room !== element);
	};
}
