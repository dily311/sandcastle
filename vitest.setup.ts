import "@testing-library/jest-dom/vitest";
import { configure } from "@testing-library/svelte";
import { vi } from "vitest";

// Pages come in files of their own. The first time a test opens one, it is compiled on the spot.
configure({ asyncUtilTimeout: 4000 });

// jsdom has none of these.
let narrow = false;
export function setNarrow(value: boolean) {
	narrow = value;
}
window.matchMedia = vi.fn((query: string) => ({
	media: query,
	// Without motion, drawers arrive at once.
	matches: query.includes("reduced-motion") || (query.includes("max-width") && narrow),
	addEventListener: () => {},
	removeEventListener: () => {},
})) as unknown as typeof window.matchMedia;
HTMLDialogElement.prototype.showModal ??= function () {
	this.open = true;
};
HTMLDialogElement.prototype.close ??= function () {
	this.open = false;
	this.dispatchEvent(new Event("close"));
};
HTMLElement.prototype.showPopover ??= function () {
	this.style.display = "block";
};
