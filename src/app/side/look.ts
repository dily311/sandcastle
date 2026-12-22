import type { Look } from "../people";

/** Sets the tokens the text of a story is drawn with. */
export const lookStyle = ({ size, width, line, font }: Look): string =>
	[size !== null && `--fs-story: ${(1.03 * size) / 100}rem`, width !== null && `--narrative-max-width: ${width}rem`, line !== null && `--lh-story: ${line}`, font === "serif" && "--font-story: var(--font-serif)"].filter(Boolean).join("; ");
