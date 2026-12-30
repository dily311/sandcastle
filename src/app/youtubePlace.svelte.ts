/** Where the open player keeps room for the video. A frame that is moved in the page loads anew, so the video is laid over this instead. */
export const youtubePlace = $state<{ slot: HTMLElement | null }>({ slot: null });
export function holdYoutube(element: HTMLElement) {
	youtubePlace.slot = element;
	return () => {
		if (youtubePlace.slot === element) youtubePlace.slot = null;
	};
}
