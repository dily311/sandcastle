import type { TextLookV1_Serialize as TextLook } from "$/lib/bindings";
import { PLAIN, type Look } from "../people";

/** The tokens the text of a story is drawn with. Null leaves one as it is. */
const tokens = ({ size, width, line, font }: Look) => ({
	"--fs-story": size === null ? null : `calc(var(--fs-story-normal) * ${size / 100})`,
	"--narrative-max-width": width === null ? null : `${width}rem`,
	"--lh-story": line === null ? null : String(line),
	"--font-story": font === "serif" ? "var(--font-serif)" : null,
});
export const lookStyle = (look: Look): string =>
	Object.entries(tokens(look))
		.flatMap(([name, value]) => (value === null ? [] : [`${name}: ${value}`]))
		.join("; ");
/** The settings keep whole numbers. */
export const lookFrom = ({ size, width, line, serif }: TextLook): Look => ({ ...PLAIN, size, width, line: line === null ? null : line / 100, font: serif ? "serif" : "sans" });
export const lookTo = ({ size, width, line, font }: Look): TextLook => ({ size, width, line: line === null ? null : Math.round(line * 100), serif: font === "serif" });
/** Every story without a look of its own. The font belongs to `fonts.ts`, which also knows the person's own. */
export function wearLook(look: Look) {
	const { style } = document.documentElement;
	for (const [name, value] of Object.entries(tokens({ ...look, font: "sans" }))) {
		if (value !== null) style.setProperty(name, value);
		else if (name !== "--font-story") style.removeProperty(name);
	}
}
