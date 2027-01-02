import type { TextLookV1_Serialize as TextLook } from "$/lib/bindings";
import type { Look } from "../people";

const LINE = 1.875;
/** The tokens the text of a story is drawn with. Null leaves one as it is. */
function tokens({ size, width, line, font }: Look) {
	const own = size !== null || line !== null || font === "serif";
	return {
		"--text-story": own ? `var(--weight-regular) calc(var(--font-16) * ${(size ?? 100) / 100}) / ${line ?? LINE} var(--font-${font === "serif" ? "serif" : "story"})` : null,
		"--width-story": width === null ? null : `${width}rem`,
	};
}
export const lookStyle = (look: Look): string =>
	Object.entries(tokens(look))
		.flatMap(([name, value]) => (value === null ? [] : [`${name}: ${value}`]))
		.join("; ");
/** The settings keep whole numbers. */
export const lookFrom = ({ size, width, line, serif }: TextLook): Look => ({ size, width, line: line === null ? null : line / 100, font: serif ? "serif" : "sans" });
export const lookTo = ({ size, width, line, font }: Look): TextLook => ({ size, width, line: line === null ? null : Math.round(line * 100), serif: font === "serif" });
/** Every story without a look of its own. The font belongs to `fonts.ts`, which also knows the person's own. */
export function wearLook(look: Look) {
	const { style } = document.documentElement;
	for (const [name, value] of Object.entries(tokens({ ...look, font: "sans" }))) {
		if (value === null) style.removeProperty(name);
		else style.setProperty(name, value);
	}
}
