/** Writes the size of the window and how it is touched onto the page, where the tokens look for them. */
const sizes = [
	["xxx-large", 1920],
	["xx-large", 1366],
	["x-large", 1024],
	["large", 640],
	["medium", 480],
	["small", 0],
] as const;
export type Size = (typeof sizes)[number][0];
export const sizeOf = (width: number): Size => sizes.find(([, from]) => width >= from)![0];

export function watchEnvironment(): () => void {
	const { dataset } = document.documentElement;
	const coarse = window.matchMedia("(pointer: coarse)");
	const update = () => {
		dataset.size = sizeOf(window.innerWidth);
		dataset.input = coarse.matches ? "touch" : "mouse";
	};
	update();
	window.addEventListener("resize", update);
	coarse.addEventListener("change", update);
	return () => {
		window.removeEventListener("resize", update);
		coarse.removeEventListener("change", update);
	};
}
