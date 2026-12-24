/** The same width as in the media queries, which cannot read a variable. */
export const NARROW = "(max-width: 900px)";
export const isNarrow = () => window.matchMedia(NARROW).matches;
/** How much larger than normal a rem is. Measured, because Android's text size setting changes
 *  what the root font size reads as, but not the length of a rem. */
export function textScale() {
	const probe = document.createElement("div");
	probe.style.cssText = "position: absolute; visibility: hidden; width: 100rem";
	document.body.append(probe);
	const width = probe.offsetWidth;
	probe.remove();
	return width ? width / 1600 : 1;
}
/** A rem in pixels. */
export const rem = () => 16 * textScale();
